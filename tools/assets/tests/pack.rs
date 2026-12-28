//! The public distribution commands can run without an editor or a game.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use taktvale_assets::Store;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(op: &str, args: &[&Path], success: bool) -> Result<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
        .arg(op)
        .args(args)
        .output()?;
    let reply: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(
        output.status.success() == success && reply["ok"] == success,
        "{op}: {reply}"
    );
    if !success {
        ensure!(reply["cause"].is_string() && reply["error"].is_string());
    }
    Ok(reply)
}

#[test]
fn ship_only_listed_objects_and_check_before_publication() -> Result<()> {
    let path = std::env::temp_dir().join(format!("pack-test-{}", std::process::id()));
    fs::create_dir(&path)?;
    let root = Temp(path);
    let cache = root.0.join("cache");
    let dist = root.0.join("dist");
    fs::create_dir(&cache)?;
    fs::create_dir(&dist)?;
    let store = Store::open(&cache)?;
    let register = |data: &[u8]| -> Result<_> {
        let file = root.0.join("authoring-name");
        fs::write(&file, data)?;
        Ok(store.register(&file)?.0)
    };
    let first = register(&[4; 3])?;
    let second = register(&[5; 65])?;
    let unused = register(b"unlisted-object")?;
    let row = |id: u32, cooked, deps: &[u32]| json!({"id":id,"kind":8,"version":2,"cooked":cooked,"dependencies":deps});
    let mut leaf = row(10, &first, &[]);
    leaf["replaceable"] = json!(true);
    let scene = row(20, &second, &[10]);
    let recipe = json!({"version":1, "target":22, "products":[scene,leaf]});
    let plan = root.0.join("list.json");
    fs::write(&plan, serde_json::to_vec(&recipe)?)?;
    let file = dist.join("scene.tvpack");
    let built = call("build-pack", &[&cache, &plan, &file], true)?;
    let bytes = fs::read(&file)?;
    assert_eq!(bytes.len(), 64 + 128 + 2 * 64 + 4 + 32);
    assert_eq!(built["file_bytes"], bytes.len());
    assert_eq!(built["index_bytes"], 164);
    assert_eq!(built["full_verified"], true);
    for name in [
        "unlisted-object",
        "authoring-name",
        unused.digest(),
        "scene.tvpack",
    ] {
        assert!(
            !bytes
                .windows(name.len())
                .any(|word| word == name.as_bytes())
        );
    }
    let pin = Path::new(built["index_blake3_256"].as_str().unwrap());
    let target = Path::new("22");
    let budget = Path::new("129");
    let id = Path::new("20");
    let relative = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
        .current_dir(&dist)
        .args(["check-pack", "scene.tvpack"])
        .args([pin, target])
        .output()?;
    assert!(!relative.status.success());
    let flag = Path::new("--mod");
    let missing = dist.join("missing");
    for args in [&[flag][..], &[flag, &missing]] {
        let mut command = vec![missing.as_path(), pin, target, budget];
        command.extend_from_slice(args);
        let error = call("load-pack", &command, false)?;
        assert_eq!(error["cause"], "Expected --mod FILE INDEX_DIGEST");
    }
    let error = call(
        "load-pack",
        &[&missing, pin, target, budget, flag, &missing, pin],
        false,
    )?;
    assert!(error["cause"].as_str().unwrap().contains("product IDs"));
    let report = call("check-pack", &[&file, pin, target], true)?;
    assert_eq!(report["products"], 2);
    assert_eq!(report["full_verified"], true);
    let window = call(
        "window-pack",
        &[
            &file,
            pin,
            target,
            budget,
            id,
            Path::new("1"),
            Path::new("2"),
        ],
        true,
    )?;
    assert_eq!(window["read_bytes"], 65);
    assert_eq!(
        window["blake3_256"],
        blake3::hash(&[5, 5]).to_hex().as_str()
    );
    assert_eq!(window["full_verified"], false);
    call(
        "window-pack",
        &[
            &file,
            pin,
            target,
            Path::new("64"),
            id,
            Path::new("1"),
            Path::new("2"),
        ],
        false,
    )?;
    call("check-pack", &[&file, pin, Path::new("21")], false)?;
    call(
        "check-pack",
        &[&file, Path::new(first.digest()), target],
        false,
    )?;
    call(
        "load-pack",
        &[&file, pin, target, Path::new("128"), id],
        false,
    )?;
    let loaded = call("load-pack", &[&file, pin, target, budget, id], true)?;
    assert_eq!(loaded["batch_bytes"], 129);
    assert_eq!(loaded["batch_reads"], 1);
    assert_eq!(loaded["full_verified"], false);
    assert_eq!(loaded["products"][0]["blake3_256"], first.digest());

    let overlay = dist.join("colors.tvpack");
    let replace = json!({"version":1,"target":22,"products":[row(10, &second, &[])]});
    fs::write(&plan, serde_json::to_vec(&replace)?)?;
    call("build-pack", &[&cache, &plan, &file], false)?;
    assert_eq!(fs::read(&file)?, bytes);
    let replacement = call("build-pack", &[&cache, &plan, &overlay], true)?;
    let mod_pin = Path::new(replacement["index_blake3_256"].as_str().unwrap());
    let loaded = call(
        "load-pack",
        &[
            &file,
            pin,
            target,
            Path::new("130"),
            Path::new("--mod"),
            &overlay,
            mod_pin,
            id,
        ],
        true,
    )?;
    assert_eq!(loaded["batch_reads"], 2);
    assert_eq!(loaded["products"][0]["blake3_256"], second.digest());

    let failed = dist.join("failed.tvpack");
    for invalid in [
        json!([1, 22, [leaf]]),
        json!({"version":2,"target":22,"products":[leaf]}),
        json!({"version":1,"target":22,"products":[scene]}),
        json!({"version":1,"target":22,"products":[leaf,leaf]}),
        json!({"version":1,"target":22,"products":[leaf],"source":"unused"}),
    ] {
        fs::write(&plan, serde_json::to_vec(&invalid)?)?;
        call("build-pack", &[&cache, &plan, &failed], false)?;
    }
    fs::write(&plan, serde_json::to_vec(&recipe)?)?;
    call("build-pack", &[&cache, &plan, &cache.join("bad")], false)?;
    fs::write(cache.join(second.digest()), [0; 65])?;
    call("build-pack", &[&cache, &plan, &failed], false)?;
    assert!(!failed.exists());
    assert_eq!(fs::read_dir(&dist)?.count(), 2);
    assert_eq!(fs::read(&file)?, bytes);
    let mut changed = bytes;
    changed[0] ^= 1;
    fs::write(&file, changed)?;
    call("load-pack", &[&file, pin, target, budget, id], false)?;
    call("check-pack", &[&file, pin, target], false)?;
    Ok(())
}
