use super::*;
use taktvale_action::{hunt::Script, party::Timeline};

const TAPE: &str = "scenes/bellback.tvh";

fn record(data: &[u8]) -> Result<Timeline> {
    let mut tape = Timeline::new(Script::read(data)?)?;
    while !tape.complete() {
        tape.commit(tape.hunt().scripted())?;
    }
    Ok(tape)
}

const LAUNCH: [(&str, &str, &str); 5] = [
    ("Play-Bellback", "hunt", "--light dusk hunt"),
    (
        "Watch-Bellback",
        "hunt",
        "--light dusk hunt replay scenes/bellback.tvh",
    ),
    ("Explore-Lantern-Tor", "tor", "--light day play"),
    ("Build-Alder-Reach", "camp", "--light dusk camp play --fair"),
    (
        "Watch-Harvest-Fair",
        "camp",
        "--light night camp demo --fair",
    ),
];
fn launcher(scene: &str, action: &str, mesh: bool, windows: bool) -> String {
    let mut args = String::new();
    if mesh {
        args.push_str(&format!("--mesh terrain/{scene}.tvm --cache-mib 24 "));
    }
    args.push_str(action);
    if windows {
        format!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n.\\taktvale-3d.exe {args}\r\nif errorlevel 1 (pause & exit /b 1)\r\n"
        )
    } else {
        format!(
            "#!/bin/sh\nset -eu\ncd -P -- \"$(dirname -- \"$0\")\"\nexec ./taktvale-3d {args}\n"
        )
    }
}
fn client(dir: &Path, name: &str) -> Command {
    let mut cmd = Command::new(dir.join(binary(name)));
    cmd.current_dir(dir).stdin(Stdio::null());
    cmd
}
pub fn install(root: &Path, stage: &Path, mesh: bool) -> Result<Value> {
    let samples = stage.join("scenes");
    let cameras = stage.join("cameras");
    fs::create_dir(&samples)?;
    fs::create_dir(&cameras)?;
    for file in [
        "bellback.json",
        "alder-reach.json",
        "lantern-tor.json",
        "crossfire.json",
        "session.json",
    ] {
        fs::copy(root.join("action/examples").join(file), samples.join(file))?;
    }
    record(&fs::read(samples.join("bellback.json"))?)?.save(&stage.join(TAPE))?;
    fs::copy(
        root.join("viewer/scenes/alder-fair.json"),
        samples.join("alder-fair.json"),
    )?;
    for file in ["hunt.json", "impact.json", "camp.json", "tor.json"] {
        fs::copy(root.join("viewer/cameras").join(file), cameras.join(file))?;
    }
    for (label, scene, args) in LAUNCH {
        let ext = if cfg!(windows) { "cmd" } else { "sh" };
        let path = stage.join(format!("{label}.{ext}"));
        fs::write(&path, launcher(scene, args, mesh, cfg!(windows)))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
        }
    }
    fs::write(stage.join("START-HERE.md"), include_str!("START-HERE.md"))?;
    let mut info = json!({});
    if mesh {
        fs::create_dir(stage.join("terrain"))?;
        for scene in ["hunt", "tor", "camp"] {
            let file = format!("terrain/{scene}.tvm");
            run(client(stage, "taktvale-3d").args(["mesh", "cook-indexed", scene, &file]))?;
            info[scene] = verify(stage, scene)?;
        }
    }
    Ok(info)
}
fn verify(dir: &Path, scene: &str) -> Result<Value> {
    let file = format!("terrain/{scene}.tvm");
    let data: Value = serde_json::from_slice(&run(
        client(dir, "taktvale-3d").args(["mesh", "verify", &file])
    )?)?;
    ensure!(
        data["version"] == 2
            && data["scene"] == scene
            && data["pages"].as_u64().is_some_and(|p| p > 0)
            && data["pages"] == data["checked_pages"],
        "Missing mesh pages in {scene}"
    );
    Ok(data)
}
pub fn exercise(dir: &Path, out: &Path, mesh: bool) -> Result<()> {
    let fair = "scenes/alder-fair.json";
    let fair_bytes = fs::read(dir.join(fair))?;
    ensure!(
        run(client(dir, "taktvale-3d").args(["camp", "fair"]))? == fair_bytes,
        "Fair differs from the client"
    );
    let response: Value = serde_json::from_slice(&run(client(dir, "taktvale")
        .args(["camp", "run"])
        .stdin(fs::File::open(dir.join(fair))?))?)?;
    ensure!(
        response["summary"]["committed"] == 75
            && response["summary"]["refused"] == 0
            && response["final"]["tick"] == 775,
        "Fair playback failed"
    );
    let world = out.join("test world");
    let saved: Value = serde_json::from_slice(&run(client(dir, "taktvale-camp")
        .args(["upgrade", fair])
        .arg(&world))?)?;
    let opened: Value = serde_json::from_slice(&run(client(dir, "taktvale-camp")
        .arg("inspect")
        .arg(&world))?)?;
    ensure!(
        saved["cursor"] == 155
            && saved["tip"] == opened["tip"]
            && opened["world"] == response["final"],
        "Fair save did not match playback"
    );
    let cues: Value = serde_json::from_slice(&run(
        client(dir, "taktvale-3d").args(["hunt", "cues", "62", "1"])
    )?)?;
    ensure!(
        cues["frames"][0]["hits"][0]["check"]["candidate"]["damage"] == 42,
        "Missing crown hit"
    );
    let replay: Value = serde_json::from_slice(&run(
        client(dir, "taktvale-party").args(["replay", TAPE, "62"])
    )?)?;
    let again: Value = serde_json::from_slice(&run(
        client(dir, "taktvale-3d").args(["hunt", "cues", "62", "1", "--replay", TAPE])
    )?)?;
    let tape = record(&fs::read(dir.join("scenes/bellback.json"))?)?;
    ensure!(
        again == cues
            && replay["complete"] == true
            && replay["trace"] == tape.digest()
            && replay["frame"]["tick"] == 62,
        "Recorded party diverged"
    );
    let draft = out.join("test character.json");
    run(client(dir, "taktvale-art")
        .args(["draft", "warden"])
        .arg(&draft))?;
    let model: Value = serde_json::from_slice(&fs::read(draft)?)?;
    let parts = model["parts"]
        .as_array()
        .context("Missing character parts")?;
    let names = [
        "tunic", "mantle", "mask", "hat", "trouser", "greave", "boot", "sleeve", "gauntlet",
        "glove", "grip", "sabre",
    ];
    ensure!(
        parts.len() == names.len()
            && names
                .iter()
                .all(|&name| parts.iter().any(|p| p["name"] == name)),
        "Incomplete character draft"
    );
    for scene in ["hunt", "camp", "tor"] {
        let embedded: Value =
            serde_json::from_slice(&run(client(dir, "taktvale-3d").args(["shots", scene]))?)?;
        ensure!(
            embedded
                == serde_json::from_slice::<Value>(&fs::read(
                    dir.join(format!("cameras/{scene}.json"))
                )?)?,
            "Camera plan changed"
        );
        if mesh {
            verify(dir, scene)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_archive_precedes_the_presentation_and_command() {
        for (_, scene, args) in LAUNCH {
            for windows in [true, false] {
                let v = launcher(scene, args, true, windows);
                let plain = launcher(scene, args, false, windows);
                assert!(v.contains(&format!("--mesh terrain/{scene}.tvm --cache-mib 24 {args}")));
                assert!(!plain.contains("--mesh"));
                assert!(plain.contains(args));
                assert_eq!(v.contains("\r\n"), windows);
            }
        }
    }
}
