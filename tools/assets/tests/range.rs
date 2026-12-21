//! Range fetches use a separate trusted manifest and preserve whole-object CLI behavior.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Barrier,
};
use taktvale_assets::{Status, Store, range::Manifest};

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Result<Self> {
        let path =
            std::env::temp_dir().join(format!(".asset-range-{label}-{}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(op: &str, args: &[&Path], ok: bool) -> Result<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
        .arg(op)
        .args(args)
        .output()?;
    let reply: Value =
        serde_json::from_slice(&output.stdout).context("Expected one JSON response")?;
    ensure!(
        output.status.success() == ok && reply["ok"] == ok,
        "{op}: {reply}"
    );
    Ok(reply)
}

fn identity(bytes: &[u8]) -> Value {
    json!({"algorithm": "blake3-256", "digest": blake3::hash(bytes).to_hex().as_str(), "bytes": bytes.len()})
}

fn entry(id: &str, offset: usize, data: &[u8]) -> Value {
    json!({"id": id, "offset": offset, "kind": "common_data", "codec": "raw", "stored": identity(data), "decoded_bytes": data.len()})
}

fn manifest(source: &[u8], entries: Vec<Value>) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&json!({
        "version": 1, "target": "common", "source": identity(source), "chunks": entries
    }))?)
}

#[test]
fn cli_verifies_and_reuses_only_the_selected_range() -> Result<()> {
    let scratch = Scratch::new("cli")?;
    let source = scratch.0.join("origin.bin");
    let sidecar = scratch.0.join("manifest.json");
    let cache = scratch.0.join("cache");
    fs::create_dir(&cache)?;
    // The selected span crosses a 64 KiB reader block and is separated from the next entry.
    let mut original = vec![b'x'; 128 * 1024];
    let data = (0..65_543).map(|i| (i % 239) as u8).collect::<Vec<_>>();
    let offset = 19;
    original[offset..offset + data.len()].copy_from_slice(&data);
    original[100_001..100_007].copy_from_slice(b"second");
    fs::write(&source, &original)?;
    let document = manifest(
        &original,
        vec![
            entry("second", 100_001, b"second"),
            entry("selected", offset, &data),
        ],
    )?;
    fs::write(&sidecar, &document)?;
    let digest = blake3::hash(&document).to_hex();
    let request = |origin: &Path, expected: &str, id: &str, ok| {
        call(
            "fetch-range",
            &[&sidecar, Path::new(expected), origin, &cache, Path::new(id)],
            ok,
        )
    };
    let authored = call(
        "hash-range",
        &[&source, Path::new("19"), Path::new("65543")],
        true,
    )?;
    assert_eq!(authored["range"]["stored"], identity(&data));
    assert_eq!(authored["range"]["source_bytes"], original.len());
    assert!(
        request(&source, &"1".repeat(64), "selected", false)?["error"]
            .as_str()
            .unwrap()
            .contains("manifest digest mismatch")
    );
    request(&source, &digest, "missing", false)?;
    // A file with the wrong archive length and a same-length range substitution both fail.
    fs::write(&source, &original[..offset + 1])?;
    assert!(
        request(&source, &digest, "selected", false)?["error"]
            .as_str()
            .unwrap()
            .contains("source length differs")
    );
    let mut tampered = original.clone();
    tampered[offset + 3] ^= 1;
    fs::write(&source, &tampered)?;
    assert!(
        request(&source, &digest, "selected", false)?["error"]
            .as_str()
            .unwrap()
            .contains("Range digest mismatch")
    );
    assert_eq!(fs::read_dir(&cache)?.count(), 0);

    // Only the requested bytes are checked, so a change outside the span is allowed.
    tampered[offset + 3] ^= 1;
    tampered[100_003] ^= 1;
    fs::write(&source, &tampered)?;
    let first = request(&source, &digest, "selected", true)?;
    assert_eq!(first["range"]["status"], "published");
    assert_eq!(first["range"]["transferred_bytes"], data.len());
    assert_eq!(first["range"]["manifest_digest"], digest.as_str());
    assert_eq!(first["source_full_verified"], false);
    let object = cache.join(
        first["range"]["stored"]["digest"]
            .as_str()
            .context("Cache identity")?,
    );
    assert_eq!(fs::read(&object)?, data);
    assert_eq!(fs::read_dir(&cache)?.count(), 1);
    let offline = scratch.0.join("absent").join("origin.bin");
    let hit = request(&offline, &digest, "selected", true)?;
    assert_eq!(hit["range"]["status"], "existing");
    assert_eq!(hit["range"]["transferred_bytes"], 0);
    assert!(
        request(&source, &digest, "second", false)?["error"]
            .as_str()
            .unwrap()
            .contains("Range digest mismatch")
    );
    assert_eq!(fs::read_dir(&cache)?.count(), 1);

    fs::write(&object, vec![0; data.len()])?;
    assert!(
        request(&source, &digest, "selected", false)?["error"]
            .as_str()
            .unwrap()
            .contains("Object identity mismatch")
    );
    fs::write(&object, b"x")?;
    assert!(
        request(&offline, &digest, "selected", false)?["error"]
            .as_str()
            .unwrap()
            .contains("Object length differs")
    );
    assert_eq!(fs::read(&object)?, b"x");
    assert_eq!(fs::read(&source)?, tampered);
    Ok(())
}

#[test]
fn racing_range_requests_publish_one_object_and_verify_the_winner() -> Result<()> {
    let scratch = Scratch::new("race")?;
    let source = scratch.0.join("origin.bin");
    let cache = scratch.0.join("cache");
    fs::create_dir(&cache)?;
    let store = Store::open(&cache)?;
    let data = b"fenced payload";
    fs::write(&source, data)?;
    let encoded = manifest(data, vec![entry("a", 1, &data[1..5])])?;
    let manifest = Manifest::parse(&encoded, &blake3::hash(&encoded).to_hex())?;
    let ready = Barrier::new(2);
    let race = || {
        ready.wait();
        manifest.fetch(&source, &store, "a")
    };
    let (one, two) = std::thread::scope(|scope| -> Result<_> {
        let left = scope.spawn(race);
        let right = scope.spawn(race);
        Ok((
            left.join().expect("Range worker")?,
            right.join().expect("Range worker")?,
        ))
    })?;
    assert_ne!(one.status, two.status);
    assert!([one.status, two.status].contains(&Status::Published));
    assert_eq!(one.stored, two.stored);
    assert_eq!(fs::read(cache.join(one.stored.digest()))?, &data[1..5]);
    assert_eq!(fs::read_dir(&cache)?.count(), 1);
    Ok(())
}

#[test]
fn indexing_authenticates_the_source_including_gaps_and_sorts_the_output() -> Result<()> {
    let scratch = Scratch::new("index")?;
    let source = scratch.0.join("source.raw");
    let layout = scratch.0.join("layout.json");
    let root = scratch.0.join("store");
    let cache = scratch.0.join("cache");
    fs::create_dir(&root)?;
    fs::create_dir(&cache)?;
    let data: Vec<u8> = (0..150_000).map(|i| (i % 251) as u8).collect();
    fs::write(&source, &data)?;
    let mut plan = json!({
        "version":1, "target":"client", "source": identity(&data),
        "chunks":[
            {"id":"tail","kind":"material_mip","offset":149997,"bytes":3},
            {"id":"mesh","kind":"mesh_page","offset":15,"bytes":131057},
            {"id":"start","kind":"material_mip","offset":0,"bytes":15},
            {"id":"first","kind":"material_mip","offset":131072,"bytes":16}
        ]
    });
    let publish = |value: &Value, ok| -> Result<Value> {
        fs::write(&layout, serde_json::to_vec(value)?)?;
        call("index-ranges", &[&layout, &source, &root], ok)
    };
    let mut altered = data.clone();
    altered[140_000] ^= 1;
    fs::write(&source, altered)?;
    ensure!(
        publish(&plan, false)?["error"]
            .as_str()
            .unwrap()
            .contains("identity mismatch")
    );
    ensure!(fs::read_dir(&root)?.count() == 0);
    fs::write(&source, &data)?;
    let reply = publish(&plan, true)?;
    assert_eq!(reply["source_full_verified"], true);
    assert_eq!(reply["status"], "published");
    plan["chunks"].as_array_mut().unwrap().reverse();
    let again = publish(&plan, true)?;
    assert_eq!(again["status"], "existing");
    assert_eq!(again["manifest"], reply["manifest"]);
    let digest = reply["manifest"]["digest"].as_str().unwrap();
    let manifest = root.join(digest);
    let bytes = fs::read(&manifest)?;
    assert_eq!(identity(&bytes), reply["manifest"]);
    let parsed: Value = serde_json::from_slice(&bytes)?;
    for (index, (id, a, b)) in [
        ("start", 0, 15),
        ("mesh", 15, 131072),
        ("first", 131072, 131088),
        ("tail", 149997, 150000),
    ]
    .into_iter()
    .enumerate()
    {
        let chunk = &parsed["chunks"][index];
        assert_eq!(chunk["id"], id);
        assert_eq!(chunk["stored"], identity(&data[a..b]));
        let fetch = call(
            "fetch-range",
            &[&manifest, Path::new(digest), &source, &cache, Path::new(id)],
            true,
        )?;
        assert_eq!(fetch["range"]["transferred_bytes"], b - a);
        assert_eq!(fetch["range"]["stored"], chunk["stored"]);
    }
    plan["chunks"][0]["offset"] = json!(0);
    publish(&plan, false)?;
    assert_eq!(fs::read_dir(&root)?.count(), 1);
    Ok(())
}
