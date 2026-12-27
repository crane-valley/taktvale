use super::*;
use tempfile::TempDir;

fn sample(wood: &str, count: &str) -> String {
    format!(
        "id\t{}\tcontext\r\nWood\tWood\t{wood}{}\tResource name\r\nStock\tStock {{n}}\t{count}{}\tAmount in storage",
        LANGUAGES.join("\t"),
        "\tWood".repeat(8),
        "\tStock {n}".repeat(8)
    )
}

struct Files {
    root: TempDir,
    table: String,
    batch: String,
}

impl Files {
    fn new(data: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let table = root
            .path()
            .join("Public game.tsv")
            .to_str()
            .unwrap()
            .to_owned();
        let batch = root.path().join("job.json").to_str().unwrap().to_owned();
        fs::write(&table, data).unwrap();
        Self { root, table, batch }
    }

    fn update(&self, verb: &str, job: &impl Serialize) -> Result<Value> {
        fs::write(&self.batch, serde_json::to_vec(job)?).unwrap();
        execute(&[
            verb.into(),
            self.table.clone(),
            "ja".into(),
            self.batch.clone(),
        ])
    }
}

#[test]
fn filter_drafts_and_compare_by_id_even_after_a_reorder() {
    let current = sample("", "在庫 {qty}");
    let files = Files::new(&current);
    let mut draft = export(&files.table, "ja", &["--pending".into()]).unwrap();
    assert_eq!(draft.entries.len(), 2);
    assert_eq!(draft.entries[0].reason.as_deref(), Some("missing"));
    assert_eq!(draft.entries[1].reason.as_deref(), Some("invalid"));
    assert_eq!(draft.entries[1].context, "Amount in storage");
    draft.entries[0].translation = Some("木材".into());
    let preview = files.update("preview", &draft).unwrap();
    assert_eq!(preview["written"], false);
    assert_eq!(preview["changed"], json!(["Wood"]));
    assert_eq!(preview["complete"], false);
    assert_eq!(load(&files.table).unwrap(), current);
    assert_eq!(files.update("apply", &draft).unwrap()["written"], true);
    assert_eq!(load(&files.table).unwrap(), sample("木材", "在庫 {qty}"));
    let check = ["check".into(), files.table.clone()];
    assert!(execute(&check).is_err());
    let mut rest = export(&files.table, "ja", &["--pending".into()]).unwrap();
    assert_eq!(rest.entries.len(), 1);
    rest.entries[0].translation = Some("在庫 {n}".into());
    assert_eq!(files.update("apply", &rest).unwrap()["complete"], true);
    assert_eq!(execute(&check).unwrap()["messages"], 2);
    assert_eq!(load(&files.table).unwrap(), sample("木材", "在庫 {n}"));

    let old = sample("木材", "在庫 {n}").replace("Stock {n}", "Old {n}");
    let lines: Vec<_> = old.lines().collect();
    fs::write(&files.batch, [lines[0], lines[2], lines[1]].join("\n")).unwrap();
    let changes = export(&files.table, "ja", &["--since".into(), files.batch.clone()]).unwrap();
    assert_eq!(changes.entries.len(), 1);
    let entry = &changes.entries[0];
    assert_eq!(entry.reason.as_deref(), Some("source_changed"));
    assert_eq!(entry.previous_source.as_deref(), Some("Old {n}"));
    assert_eq!(entry.source, "Stock {n}");
}

#[test]
fn source_can_be_japanese_and_parallel_edits_keep_other_languages() {
    let original = sample("木", "在庫 {n}");
    let files = Files::new(&original);
    let mut change = export(&files.table, "ja", &[]).unwrap();
    change.entries[0].translation = Some("木材".into());
    let other = original.replace("\tWood\tWood\t", "\t木料\t木材\t");
    assert_ne!(original, other);
    fs::write(&files.table, &other).unwrap();
    files.update("apply", &change).unwrap();
    assert_eq!(
        load(&files.table).unwrap(),
        other.replace("\t木\t", "\t木材\t")
    );
    assert!(files.update("apply", &change).is_err());

    let mut english = export(
        &files.table,
        "en",
        &["--from".into(), "ja".into(), "--id".into(), "Wood".into()],
    )
    .unwrap();
    assert_eq!(english.entries.len(), 1);
    assert_eq!(english.entries[0].source, "木材");
    english.entries[0].translation = Some("Timber".into());
    let (output, ids) = revise(&load(&files.table).unwrap(), "en", &english).unwrap();
    assert!(output.contains("Wood\tTimber\t木材\t"));
    assert_eq!(ids, ["Wood"]);
    assert!(export(&files.table, "en", &[]).is_err());
    assert!(export(&files.table, "unknown", &[]).is_err());
    assert!(export(&files.table, "ja", &["--id".into(), "Gone".into()]).is_err());
}

#[test]
fn stale_or_invalid_batches_cannot_partially_modify_the_file() {
    let original = sample("木", "在庫 {n}");
    let files = Files::new(&original);
    let mut draft = export(&files.table, "ja", &[]).unwrap();
    draft.entries[0].translation = Some("木材".into());
    let good = serde_json::to_value(draft).unwrap();
    for bad in ["", "{}", "{n:msg}", "{k}", "bad\t{n}", "bad\n{n}", "{n}{n}"] {
        let mut job = good.clone();
        job["entries"][1]["translation"] = json!(bad);
        assert!(files.update("apply", &job).is_err());
    }
    for key in ["id", "source", "current", "context", "path"] {
        let mut job = good.clone();
        job["entries"][0][key] = json!("New");
        assert!(files.update("apply", &job).is_err());
    }
    for key in ["format", "target", "path"] {
        let mut job = good.clone();
        job[key] = json!("zh-CN");
        assert!(files.update("apply", &job).is_err());
    }
    let mut duplicate = good.clone();
    duplicate["entries"][1] = good["entries"][0].clone();
    assert!(files.update("apply", &duplicate).is_err());
    assert_eq!(load(&files.table).unwrap(), original);

    let reserved = files.root.path().join(".Public game.tsv.localize.tmp");
    fs::write(&reserved, "other writer").unwrap();
    assert!(files.update("apply", &good).is_err());
    assert_eq!(load(&reserved.to_string_lossy()).unwrap(), "other writer");
    assert_eq!(load(&files.table).unwrap(), original);
}

#[test]
fn missing_notes_are_optional_and_catalog_sets_reject_conflicting_ids() {
    let original = sample("木材", "在庫 {n}");
    let plain = original
        .lines()
        .map(|s| s.rsplit_once('\t').unwrap().0)
        .collect::<Vec<_>>()
        .join("\n");
    let files = Files::new(&plain);
    let job = export(&files.table, "ja", &[]).unwrap();
    assert!(job.entries[0].context.is_empty());
    assert_eq!(files.update("apply", &job).unwrap()["written"], false);
    let duplicate = ["check".into(), files.table.clone(), files.table.clone()];
    assert!(execute(&duplicate).is_err());
}
