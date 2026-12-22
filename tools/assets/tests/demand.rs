//! Demand plans describe missing objects without a source file or cache writes.
use anyhow::Result;
use serde_json::{Value, json};
use std::{collections::BTreeMap, ffi::OsString, fs, path::PathBuf};
use taktvale_assets::{Store, range::Manifest};

const SOURCE: &str = "samehead!sametail-datasame";
// `early` aliases `middle` and `late`, which exposes any use of unselected offsets.
const RANGES: [(&str, u64, &str); 5] = [
    ("early", 0, "same"),
    ("head", 4, "head!"),
    ("middle", 9, "same"),
    ("tail", 13, "tail-data"),
    ("late", 22, "same"),
];

fn digest(data: impl AsRef<[u8]>) -> String {
    blake3::hash(data.as_ref()).to_hex().to_string()
}

fn identity(data: &str) -> Value {
    json!({"algorithm": "blake3-256", "digest": digest(data), "bytes": data.len()})
}

struct Fixture {
    root: PathBuf,
    cache: Store,
    manifest: Manifest,
    encoded: Vec<u8>,
    digest: String,
}

impl Fixture {
    fn new(label: &str) -> Result<Self> {
        let chunks: Vec<_> = RANGES
            .iter()
            .rev()
            .map(|&(id, offset, data)| {
                json!({
                    "id": id, "kind": "common_data", "offset": offset, "codec": "raw",
                    "decoded_bytes": data.len(), "stored": identity(data)
                })
            })
            .collect();
        let document = json!({
            "version": 1, "target": "common", "source": identity(SOURCE), "chunks": chunks
        });
        let encoded = serde_json::to_vec(&document)?;
        let digest = digest(&encoded);
        let manifest = Manifest::parse(&encoded, &digest)?;
        let name = format!(".asset-demand-{label}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let cache = root.join("cache");
        fs::create_dir(&root)?;
        fs::create_dir(&cache)?;
        Ok(Self {
            cache: Store::open(&cache)?,
            root,
            manifest,
            encoded,
            digest,
        })
    }

    fn demand(&self, ids: &[&str]) -> Result<Value> {
        self.manifest.demand(&self.cache, ids)
    }

    fn error(&self, ids: &[&str]) -> String {
        format!("{:#}", self.demand(ids).unwrap_err())
    }

    fn object(&self, data: &str) -> PathBuf {
        self.cache.root().join(digest(data))
    }

    fn cached(&self) -> Result<BTreeMap<OsString, Vec<u8>>> {
        fs::read_dir(self.cache.root())?
            .map(|entry| {
                let entry = entry?;
                Ok((entry.file_name(), fs::read(entry.path())?))
            })
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn command_matches_the_api_and_errors_have_no_partial_plan() -> Result<()> {
    let fixture = Fixture::new("cli")?;
    let path = fixture.root.join("manifest.json");
    fs::write(&path, &fixture.encoded)?;
    let call = |digest: &str, ids: &[&str], success: bool| -> Result<Value> {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
            .arg("plan-ranges")
            .arg(&path)
            .arg(digest)
            .arg(fixture.cache.root())
            .args(ids)
            .output()?;
        let report: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(output.status.success(), success, "{report}");
        assert_eq!(report["ok"], success);
        if !success {
            assert!(report.get("objects").is_none());
            assert!(report.get("missing_bytes").is_none());
        }
        Ok(report)
    };
    let ids = ["late", "head", "early", "head"];
    let request = || call(&fixture.digest, &ids, true);
    assert_eq!(request()?, fixture.demand(&ids)?);
    fs::write(fixture.object("same"), "same")?;
    assert_eq!(request()?, fixture.demand(&ids)?);
    assert_eq!(
        call(&"0".repeat(64), &ids, false)?["cause"],
        "Range manifest digest mismatch"
    );
    call(&fixture.digest, &[], false)?;
    call(&fixture.digest, &["early", "missing"], false)?;
    fs::write(fixture.object("head!"), "HEAD!")?;
    let failure = call(&fixture.digest, &ids, false)?;
    assert!(failure["error"].as_str().unwrap().contains("Range head"));
    assert_eq!(fs::read(fixture.object("head!"))?, b"HEAD!");
    Ok(())
}

#[test]
fn shuffled_repeats_and_selected_aliases_share_one_plan() -> Result<()> {
    let fixture = Fixture::new("plan")?;
    let plan = fixture.demand(&["late", "tail", "middle", "late"])?;
    let expected = json!({
        "ok": true,
        "version": 1,
        "manifest_digest": fixture.digest,
        "target": "common",
        "source_full_verified": false,
        "requested_ids": 4,
        "unique_ids": 3,
        "logical_bytes": 17,
        "unique_objects": 2,
        "verified_bytes": 0,
        "missing_bytes": 13,
        "objects": [
            {
                "identity": identity("same"),
                "state": "missing",
                "ids": ["middle", "late"],
                "representative_id": "middle",
                "representative_offset": 9
            },
            {
                "identity": identity("tail-data"),
                "state": "missing",
                "ids": ["tail"],
                "representative_id": "tail",
                "representative_offset": 13
            }
        ]
    });
    assert_eq!(plan, expected);
    let reordered = fixture.demand(&["middle", "late", "tail", "middle"])?;
    assert_eq!(reordered.to_string(), plan.to_string());
    Ok(())
}

#[test]
fn fetching_each_representative_turns_its_miss_into_a_hit() -> Result<()> {
    let fixture = Fixture::new("fetch")?;
    let source = fixture.root.join("source.bin");
    fs::write(&source, SOURCE)?;
    let ids = ["tail", "late", "head", "middle"];
    let steps = [("head", 5), ("middle", 4), ("tail", 9)];
    let mut verified = 0_u64;
    for (step, (id, bytes)) in steps.into_iter().enumerate() {
        let before = fixture.demand(&ids)?;
        assert_eq!(before["verified_bytes"], verified);
        assert_eq!(before["missing_bytes"], 18 - verified);
        let object = &before["objects"][step];
        assert_eq!(object["state"], "missing");
        assert_eq!(object["representative_id"], id);
        let fetch = fixture.manifest.fetch(&source, &fixture.cache, id)?;
        assert_eq!(fetch.transferred_bytes, bytes);
        let after = fixture.demand(&ids)?;
        assert_eq!(after["objects"][step]["state"], "verified");
        verified += bytes;
    }
    let complete = fixture.demand(&ids)?;
    assert_eq!(complete["unique_objects"], 3);
    assert_eq!(complete["verified_bytes"], 18);
    assert_eq!(complete["missing_bytes"], 0);

    fs::remove_file(fixture.object("same"))?;
    let evicted = fixture.demand(&ids)?;
    assert_eq!(evicted["objects"][1]["state"], "missing");
    assert_eq!(evicted["verified_bytes"], 14);
    assert_eq!(evicted["missing_bytes"], 4);
    Ok(())
}

#[test]
fn invalid_selections_fail_before_any_cache_lookup() -> Result<()> {
    let fixture = Fixture::new("invalid")?;
    // Looking up `head` would report damage, so these errors prove no lookup happened.
    fs::write(fixture.object("head!"), "HEAD!")?;
    for (ids, expected) in [
        (vec![], "Requested range count out of bounds"),
        (vec!["head"; 4097], "Requested range count out of bounds"),
        (vec!["head", "\u{1b}[2J"], "Invalid range ID at index 1"),
        (vec!["head", "absent"], "Unknown range ID at index 1"),
    ] {
        assert_eq!(fixture.error(&ids), expected);
    }
    let repeated = fixture.demand(&["tail"; 4096])?;
    assert_eq!(repeated["requested_ids"], 4096);
    assert_eq!(repeated["unique_ids"], 1);
    assert_eq!(repeated["logical_bytes"], 9);
    Ok(())
}

#[test]
fn damaged_selected_objects_are_never_reported_as_missing() -> Result<()> {
    let fixture = Fixture::new("damaged")?;
    let object = fixture.object("same");
    let rejects = |reason: &str| {
        let error = fixture.error(&["tail", "late", "middle"]);
        assert!(error.starts_with("Range middle: "), "{error}");
        assert!(error.contains(reason), "{error}");
    };
    for (data, reason) in [
        ("SAME", "Object identity mismatch"),
        ("sam", "Object length differs"),
    ] {
        fs::write(&object, data)?;
        rejects(reason);
        assert_eq!(fs::read_to_string(&object)?, data);
    }
    fs::remove_file(&object)?;
    fs::create_dir(&object)?;
    rejects("not a regular file");
    fs::remove_dir(&object)?;

    #[cfg(unix)]
    {
        let target = fixture.root.join("target");
        std::os::unix::fs::symlink(&target, &object)?;
        rejects("symbolic link");
        fs::write(&target, "same")?;
        rejects("symbolic link");
    }
    Ok(())
}

#[test]
fn unselected_payloads_are_ignored_and_the_cache_is_unchanged() -> Result<()> {
    let fixture = Fixture::new("unselected")?;
    fs::write(fixture.object("same"), "same")?;
    fs::write(fixture.object("head!"), "HEAD!")?;
    fs::write(fixture.cache.root().join("unrelated"), "kept")?;
    let before = fixture.cached()?;
    let plan = fixture.demand(&["late", "tail"])?;
    assert_eq!(plan["verified_bytes"], 4);
    assert_eq!(plan["missing_bytes"], 9);
    assert_eq!(plan["objects"][0]["representative_id"], "tail");
    let late = &plan["objects"][1];
    assert_eq!(late["state"], "verified");
    assert_eq!(late["ids"], json!(["late"]));
    assert_eq!(late["representative_offset"], 22);
    assert_eq!(fixture.cached()?, before);
    assert_eq!(fs::read_dir(&fixture.root)?.count(), 1);
    Ok(())
}
