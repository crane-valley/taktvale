//! Offline translation batches. Only the command line can select a file to edit.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};
use taktvale_localization::{LANGUAGES, Row, compile, rows, translation};

const FORMAT: &str = "taktvale.localization.v1";
const LIMIT: usize = 8 << 20;
const USAGE: &str = "localize check TABLE... | export TABLE TARGET [--from SOURCE] [--since OLD] [--pending] [--id ID]... | preview|apply TABLE TARGET BATCH";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    format: String,
    from: String,
    target: String,
    entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    context: String,
    source: String,
    current: String,
    translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_source: Option<String>,
}

fn read(input: impl Read) -> Result<String> {
    let mut data = String::new();
    input.take(LIMIT as u64 + 1).read_to_string(&mut data)?;
    ensure!(data.len() <= LIMIT, "Input exceeds {LIMIT} bytes");
    Ok(data)
}

fn load(name: &str) -> Result<String> {
    let file = fs::File::open(name).with_context(|| format!("Open {name}"))?;
    ensure!(file.metadata()?.is_file(), "Expected a file");
    read(file).with_context(|| format!("Read {name}"))
}

fn column(tag: &str) -> Result<usize> {
    LANGUAGES
        .iter()
        .position(|&t| t == tag)
        .with_context(|| format!("Unknown language {tag}. Use {}", LANGUAGES.join(", ")))
}

fn export(table: &str, target: &str, flags: &[String]) -> Result<Batch> {
    let mut from = "en";
    let mut baseline = None;
    let mut pending = false;
    let mut selected = BTreeSet::new();
    let mut args = flags.iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--from" => from = args.next().context(USAGE)?,
            "--since" => baseline = Some(load(args.next().context(USAGE)?)?),
            "--pending" => pending = true,
            "--id" => {
                selected.insert(args.next().context(USAGE)?.as_str());
            }
            _ => bail!("{USAGE}"),
        }
    }
    let a = column(from)?;
    let b = column(target)?;
    ensure!(a != b, "Source and target must differ");
    let mut before = BTreeMap::new();
    if let Some(data) = &baseline {
        for row in rows("baseline", data).map_err(anyhow::Error::msg)? {
            before.insert(row.id, row);
        }
    }
    let data = load(table)?;
    let all = selected.is_empty();
    let mut entries = Vec::new();
    for row in rows(table, &data).map_err(anyhow::Error::msg)? {
        if !all && !selected.remove(row.id) {
            continue;
        }
        let source = row.text[a];
        translation(source, source)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("{} {from}: invalid source", row.id))?;
        let old = before.get(row.id);
        let current = row.text[b];
        let reason = if current.trim().is_empty() {
            "missing"
        } else if old.is_some_and(|r| r.text[a] != source) {
            "source_changed"
        } else if old.is_some_and(|r| r.context != row.context) {
            "context_changed"
        } else if baseline.is_some() && old.is_none() {
            "new"
        } else if translation(source, current).is_err() {
            "invalid"
        } else if pending || baseline.is_some() {
            continue;
        } else {
            "review"
        };
        entries.push(Entry {
            id: row.id.into(),
            context: row.context.into(),
            source: source.into(),
            current: current.into(),
            translation: None,
            reason: Some(reason.into()),
            previous_source: old
                .map(|r| r.text[a])
                .filter(|s| *s != source)
                .map(str::to_owned),
        });
    }
    ensure!(selected.is_empty(), "Unknown IDs {selected:?}");
    Ok(Batch {
        format: FORMAT.into(),
        from: from.into(),
        target: target.into(),
        entries,
    })
}

fn revise(original: &str, target: &str, batch: &Batch) -> Result<(String, Vec<String>)> {
    ensure!(
        batch.format == FORMAT && batch.target == target,
        "Wrong format or target"
    );
    let a = column(&batch.from)?;
    let b = column(target)?;
    ensure!(a != b, "Source and target must differ");
    let mut by_id = BTreeMap::new();
    for entry in &batch.entries {
        ensure!(
            by_id.insert(entry.id.as_str(), entry).is_none(),
            "Duplicate ID {}",
            entry.id
        );
    }
    let parsed = rows("catalog", original).map_err(anyhow::Error::msg)?;
    let mut changes = Vec::new();
    let mut result = String::with_capacity(original.len());
    let mut lines = original.split_inclusive('\n');
    result.push_str(lines.next().unwrap());
    for (Row { id, text, context }, line) in parsed.into_iter().zip(lines) {
        let Some(entry) = by_id.remove(id).filter(|item| item.translation.is_some()) else {
            result.push_str(line);
            continue;
        };
        ensure!(
            entry.source == text[a] && entry.current == text[b] && entry.context == context,
            "{id}: source, context or current translation changed. Export again"
        );
        let next = entry.translation.as_deref().unwrap();
        translation(text[a], next)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("{id} {target}"))?;
        if next != text[b] {
            changes.push(id.to_owned());
        }
        // Preserve untouched bytes, including an optional context and the original line ending.
        let start = line.match_indices('\t').nth(b).unwrap().0 + 1;
        result.push_str(&line[..start]);
        result.push_str(next);
        result.push_str(&line[start + text[b].len()..]);
    }
    ensure!(by_id.is_empty(), "Unknown IDs {:?}", by_id.keys());
    ensure!(
        result.len() <= LIMIT,
        "Updated catalog exceeds {LIMIT} bytes"
    );
    Ok((result, changes))
}

fn replace(name: &str, original: &str, result: &str) -> Result<()> {
    let path = Path::new(name);
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && !meta.permissions().readonly(),
        "Expected a writable regular catalog"
    );
    let sibling = format!(
        ".{}.localize.tmp",
        path.file_name().unwrap().to_string_lossy()
    );
    // Reserve one sibling exclusively for cooperating writers. Recheck the
    // snapshot while holding it, then publish the entire batch in one rename.
    let mut draft = tempfile::Builder::new()
        .prefix(&sibling)
        .rand_bytes(0)
        .tempfile_in(path.parent().unwrap())
        .context("Cannot reserve the catalog draft. Check for another writer")?;
    draft.write_all(result.as_bytes())?;
    draft.as_file().set_permissions(meta.permissions())?;
    draft.as_file().sync_all()?;
    ensure!(
        load(name)? == original,
        "Catalog changed while preparing the batch"
    );
    draft.persist(path)?;
    Ok(())
}

fn execute(args: &[String]) -> Result<Value> {
    match args {
        [cmd] if cmd == "--help" || cmd == "help" => Ok(json!({
            "usage": USAGE, "languages": LANGUAGES, "format": FORMAT,
            "instructions": "Edit only translation. Null leaves a row alone. Pass - to read the batch from stdin. Run check on all catalogs in the product before building."
        })),
        [cmd, table, flags @ ..] if cmd == "check" => {
            let data = std::iter::once(table)
                .chain(flags)
                .map(|p| Ok((p.as_str(), load(p)?)))
                .collect::<Result<Vec<_>>>()?;
            let refs: Vec<_> = data.iter().map(|(p, s)| (*p, s.as_str())).collect();
            compile(&refs).map_err(anyhow::Error::msg)?;
            let count: usize = data.iter().map(|(_, s)| s.lines().count() - 1).sum();
            Ok(json!({"ok":true, "messages":count, "languages":LANGUAGES}))
        }
        [cmd, table, target, flags @ ..] if cmd == "export" => {
            Ok(serde_json::to_value(export(table, target, flags)?)?)
        }
        [cmd, table, target, path] if cmd == "preview" || cmd == "apply" => {
            let input = if path == "-" {
                read(io::stdin().lock())?
            } else {
                load(path)?
            };
            let batch: Batch = serde_json::from_str(&input)?;
            let original = load(table)?;
            let (updated, changes) = revise(&original, target, &batch)?;
            let issue = compile(&[(table, &updated)]).err();
            let write = cmd == "apply" && !changes.is_empty();
            if write {
                replace(table, &original, &updated)?;
            }
            Ok(
                json!({"ok":true, "written":write, "target":target, "changed":changes,
                "complete":issue.is_none(), "first_issue":issue}),
            )
        }
        _ => bail!("{USAGE}"),
    }
}

fn main() -> ExitCode {
    match execute(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("{}", json!({"ok":false, "error":format!("{error:#}")}));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
