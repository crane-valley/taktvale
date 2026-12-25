//! Exercise the exact binary and JSON interface a coding agent uses.
use anyhow::{Result, ensure};
use serde_json::Value;
use std::process::Command;
const CAMERA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../cameras/hearthstead.json");
const BRIEF: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../action/examples/hearthstead.json"
);
const FINAL: &str = "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d";

fn run(args: &[&str]) -> Result<Value> {
    output(Command::new(env!("CARGO_BIN_EXE_taktvale-alder")).args(args))
}

fn output(command: &mut Command) -> Result<Value> {
    let out = command.output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "Requires a hardware D3D12 device"]
fn startup_preserves_the_settlement_and_its_first_image() -> Result<()> {
    let opening = |limit: &str| {
        output(
            Command::new(env!("CARGO_BIN_EXE_taktvale-alder"))
                .env("TAKTVALE_PIPELINE_THREADS", limit)
                .args(["startup", "frame", "--hearthstead"]),
        )
    };
    let early = opening("3")?;
    let caller = opening("2")?;
    assert_eq!(caller["render"]["landscape_worker"], false);
    assert_eq!(
        early["render"]["landscape_worker"],
        taktvale_d3d12::startup_parallelism() >= 4
    );
    assert_eq!(
        early["render"]["pipeline_threads"],
        caller["render"]["pipeline_threads"]
    );
    assert_eq!(
        early["render"]["early_device"],
        caller["render"]["early_device"]
    );
    assert_eq!(early["state"], caller["state"]);
    assert_eq!(
        early["render"]["rgba_sha256"],
        caller["render"]["rgba_sha256"]
    );
    let late = run(&["startup", "frame", "--late-device", "--hearthstead"])?;
    assert_eq!(early["state"]["world"]["state"], FINAL);
    assert_eq!(early["state"], late["state"]);
    assert_eq!(
        early["render"]["early_device"],
        taktvale_d3d12::startup_parallelism() >= 2
    );
    assert_eq!(late["render"]["early_device"], false);
    assert!(early["render"]["rgba_sha256"].is_string());
    assert_eq!(
        early["render"]["rgba_sha256"],
        late["render"]["rgba_sha256"]
    );
    assert_eq!(
        early["render"]["renderer"]["luid"],
        late["render"]["renderer"]["luid"]
    );
    Ok(())
}

#[test]
fn cameras_resolve_only_after_the_hearth_exists() -> Result<()> {
    let plan = run(&["plan", "--brief", BRIEF])?;
    assert_eq!(plan, run(&["plan", "--hearthstead"])?);
    assert_eq!(plan["inputs"].as_array().unwrap().len(), 83);
    let pre = run(&["inspect", "37", "--hearthstead"])?;
    assert_eq!(pre["cursor"], 37);
    assert!(
        run(&["cameras", "37", CAMERA, "--hearthstead"])
            .unwrap_err()
            .to_string()
            .contains("building10002")
    );
    let end = run(&["cameras", "83", CAMERA, "--brief", BRIEF])?;
    assert_eq!(end["world"]["state"], FINAL);
    assert_eq!(end["cameras"].as_object().unwrap().len(), 2);
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "Requires Windows Graphics Tools and a Direct3D 12 device"]
fn verify_the_rendered_album_and_reject_substitutions() -> Result<()> {
    use std::{fs, path::PathBuf};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("Alder Hearthstead {}", std::process::id()));
    fs::create_dir(&dir)?;
    let root = Scratch(dir);
    let folder = root.0.join("Village shots");
    let name = folder.to_str().unwrap();
    let result = run(&[
        "--debug", "--lean", "--light", "dusk", "shots", "end", CAMERA, name, "--brief", BRIEF,
    ])?;
    assert_eq!(result["state"], FINAL);
    let verify = || run(&["verify", name, CAMERA, "--hearthstead"]);
    assert_eq!(verify()?["images"], 2);
    let manifest = folder.join("capture.json");
    let mut doc: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    for shot in ["shot-mill", "shot-fireside"] {
        assert_eq!(doc["geometry"][shot]["scenery_uploads"], 1);
        assert_eq!(doc["geometry"][shot]["wind_uploads"], 1);
    }
    assert!(run(&["verify", name, CAMERA, "--fair"]).is_err());
    doc["cursor"] = 37.into();
    fs::write(&manifest, serde_json::to_vec(&doc)?)?;
    assert!(verify().is_err());
    doc["cursor"] = 83.into();
    fs::write(&manifest, serde_json::to_vec(&doc)?)?;
    assert_eq!(verify()?["verified"], true);
    fs::copy(
        folder.join("shot-mill-colour.png"),
        folder.join("shot-fireside-colour.png"),
    )?;
    assert!(
        verify()
            .unwrap_err()
            .to_string()
            .contains("Mismatched pixel digest")
    );
    Ok(())
}
