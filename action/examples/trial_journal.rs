//! Checkpoints for a single participant in a private trial directory.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const STAGES: [&str; 4] = ["begin", "played", "diagnosis", "submit"];
const NOTE_MAX: u64 = 8192;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    stage: String,
    attempt: String,
    unix_ms: u64,
    previous: String,
    evidence: String,
    note: String,
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn bounded(input: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    input.take(limit + 1).read_to_end(&mut data)?;
    if data.is_empty() || data.len() as u64 > limit {
        return Err("Empty or oversized input".into());
    }
    Ok(data)
}

fn filename(stage: &str) -> String {
    format!("progress-{stage}.json")
}

fn evidence(root: &Path, attempt: &str, stage: &str) -> Result<String> {
    let path = match stage {
        "begin" => "brief.md",
        "played" if attempt.starts_with("room") => "original.txt",
        "played" if attempt.starts_with("fix") => "before.json",
        "played" => "control.json",
        _ => return Ok(String::new()),
    };
    Ok(hash(&bounded(File::open(root.join(path))?, 65536)?))
}

fn check(records: &[Record], entry: &Record, previous: &str) -> Result<()> {
    let requires_note = matches!(entry.stage.as_str(), "diagnosis" | "submit");
    if STAGES.get(records.len()) != Some(&entry.stage.as_str())
        || entry.previous != previous
        || entry.unix_ms == 0
        || !(1..=32).contains(&entry.attempt.len())
        || !entry.attempt.bytes().all(|b| b.is_ascii_alphanumeric())
        || records
            .last()
            .is_some_and(|r| r.attempt != entry.attempt || r.unix_ms > entry.unix_ms)
        || entry.note.len() > NOTE_MAX as usize
        || requires_note == entry.note.trim().is_empty()
    {
        return Err("Invalid checkpoint sequence".into());
    }
    Ok(())
}

fn load(root: &Path) -> Result<(Vec<Record>, String)> {
    let mut records = Vec::new();
    let mut previous = String::new();
    for stage in STAGES {
        let path = root.join(filename(stage));
        let file = match File::open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let bytes = bounded(file, 65536)?;
        let record: Record = serde_json::from_slice(&bytes)?;
        if stage != record.stage || evidence(root, &record.attempt, stage)? != record.evidence {
            return Err("Checkpoint or evidence mismatch".into());
        }
        check(&records, &record, &previous)?;
        previous = hash(&bytes);
        records.push(record);
    }
    Ok((records, previous))
}

fn publish(root: &Path, entry: &Record) -> Result<()> {
    let path = root.join(filename(&entry.stage));
    let pending = root.join(format!(".pending-{}-{}", std::process::id(), entry.unix_ms));
    let mut file = File::create_new(&pending)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut file, entry)?;
        file.sync_all()?;
        // The no-replace link is the commit point. A partial staging file is never a record.
        fs::hard_link(&pending, path)?;
        Ok(())
    })();
    drop(file);
    let _ = fs::remove_file(pending);
    result
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let root = Path::new(".");
    let (records, previous) = load(root)?;
    if args == ["show"] {
        println!("{}", serde_json::json!({"records":records,"head":previous}));
        return Ok(());
    }
    let stage = *STAGES.get(records.len()).ok_or("Already submitted")?;
    let attempt = match (records.first(), args.as_slice()) {
        (None, [op, id]) if op == "begin" => id.clone(),
        (Some(first), [op]) if op == stage => first.attempt.clone(),
        _ => return Err(format!("Expected {stage} or show").into()),
    };
    let note = if records.len() >= 2 {
        String::from_utf8(bounded(io::stdin().lock(), NOTE_MAX)?)?
            .trim()
            .to_owned()
    } else {
        String::new()
    };
    let entry = Record {
        stage: stage.into(),
        evidence: evidence(root, &attempt, stage)?,
        attempt,
        unix_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_millis()
            .try_into()?,
        previous,
        note,
    };
    check(&records, &entry, &entry.previous)?;
    publish(root, &entry)?;
    println!("Saved {stage} at {}", entry.unix_ms);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_requires_a_complete_prefix_and_unchanged_evidence() -> Result<()> {
        let root = env::temp_dir().join(format!(
            "tv-progress-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        fs::create_dir(&root)?;
        fs::write(root.join("brief.md"), "test")?;
        fs::write(root.join("before.json"), "{}")?;
        for (index, stage) in STAGES[..3].iter().enumerate() {
            let (rows, previous) = load(&root)?;
            let row = Record {
                stage: stage.to_string(),
                attempt: "fix1".into(),
                unix_ms: index as u64 + 1,
                evidence: evidence(&root, "fix1", stage)?,
                previous,
                note: if index == 2 {
                    "a finding".into()
                } else {
                    String::new()
                },
            };
            check(&rows, &row, &row.previous)?;
            publish(&root, &row)?;
            assert!(publish(&root, &row).is_err());
        }
        fs::write(root.join(".pending-test"), b"{")?;
        let (rows, _) = load(&root)?;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].note, "a finding");
        fs::write(root.join("before.json"), "[]")?;
        assert!(load(&root).is_err());
        fs::write(root.join("before.json"), "{}")?;
        fs::remove_file(root.join(filename("played")))?;
        assert!(load(&root).is_err());
        for name in [
            "brief.md",
            "before.json",
            ".pending-test",
            "progress-begin.json",
            "progress-diagnosis.json",
        ] {
            fs::remove_file(root.join(name))?;
        }
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn notes_are_bounded() {
        assert!(bounded(&b""[..], 1).is_err());
        assert!(bounded(&b"ab"[..], 1).is_err());
        assert_eq!(bounded(&b"a"[..], 1).unwrap(), b"a");
    }
}
