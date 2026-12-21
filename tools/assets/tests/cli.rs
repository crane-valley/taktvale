//! Exercise the JSON and exit-code contract used by an unattended asset client.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const FIRST: &str = "11111111-1111-4111-8111-111111111111";
const SECOND: &str = "22222222-2222-4222-8222-222222222222";
struct Temp(PathBuf);
impl Drop for Temp {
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
        "{op} returned {reply}"
    );
    if !ok {
        ensure!(reply["cause"].is_string() && reply["error"].is_string());
    }
    Ok(reply)
}

#[test]
fn materialize_validate_and_rekey_without_an_editor() -> Result<()> {
    let path = std::env::temp_dir().join(format!(".asset-cli-{}", std::process::id()));
    fs::create_dir(&path)?;
    let temp = Temp(path);
    let dir = &temp.0;
    let originals = dir.join("originals");
    let cache = dir.join("cache");
    let offline = dir.join("offline");
    let docs = dir.join("descriptions");
    for root in [&originals, &cache, &offline, &docs] {
        fs::create_dir(root)?;
    }
    let input = dir.join("input.bin");
    fs::write(&input, b"data")?;
    let register = || call("register", &[&originals, &input], true);
    let first = register()?;
    assert_eq!(first["status"], "published");
    let source = &first["source"];
    let digest = source["digest"].as_str().context("Digest")?;
    assert_eq!(register()?["status"], "existing");
    call(
        "verify",
        &[&originals, Path::new(digest), Path::new("4")],
        true,
    )?;
    let child = docs.join("child.json");
    let leaf = |identity: &Value| -> Result<()> {
        fs::write(
            &child,
            serde_json::to_vec(&json!({"version":1,"id":FIRST,"type":"mesh",
            "dependencies":[],"settings":{},"source":identity}))?,
        )?;
        Ok(())
    };
    leaf(source)?;
    fs::write(
        docs.join("parent.json"),
        serde_json::to_vec(&json!({
            "version":1,"id":SECOND,"type":"scene","dependencies":[FIRST],
            "settings":{},"source":source
        }))?,
    )?;
    let recipe = dir.join("recipe.json");
    let tool = json!({"version":"trial","build":source});
    fs::write(
        &recipe,
        serde_json::to_vec(&json!({
            "version":1,"target":{"platform":"common","profile":"test"},
            "product":"collision","format_version":1,"importer":tool,
            "cooker":tool,"configuration":source,
            "dependencies":[{"consumer":SECOND,"dependency":FIRST,"role":"shape"}]
        }))?,
    )?;
    let root = Path::new(SECOND);
    let key = || call("cook-key", &[&docs, root, &recipe], true);
    let original = key()?;
    assert_eq!(original["payloads_verified"], false);
    let fetch = |origin: &Path, ok| call("materialize", &[origin, &cache, &docs, root], ok);
    let reply = fetch(&originals, true)?;
    assert_eq!(reply["objects"][0]["transferred_bytes"], 4);
    assert_eq!(reply["objects"][1]["transferred_bytes"], 0);
    fs::write(&input, b"more")?;
    leaf(&register()?["source"])?;
    assert_ne!(key()?["key"], original["key"]);
    leaf(source)?;
    fs::rename(child, docs.join("moved.json"))?;
    assert_eq!(key()?, original);
    assert_eq!(
        call("graph", &[&docs], true)?["ids"],
        json!([FIRST, SECOND])
    );
    assert_eq!(fetch(&offline, true)?["objects"][0]["transferred_bytes"], 0);
    fs::write(cache.join(digest), b"oops")?;
    assert!(
        fetch(&originals, false)?["error"]
            .as_str()
            .unwrap()
            .contains(FIRST)
    );
    assert_eq!(fs::read(originals.join(digest))?, b"data");
    Ok(())
}
