use super::*;
use std::io::Read;
use taktvale_action::{hunt::Script, party::Timeline};

const TAPE: &str = "scenes/bellback.tvh";

pub(super) fn scene(path: &Path) -> Result<Vec<u8>> {
    bounded(path, 16 * 1024)
}

pub(super) fn bounded(path: &Path, limit: u32) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular file");
    let mut data = Vec::new();
    file.take(u64::from(limit) + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= limit as usize, "File exceeds {limit} bytes");
    Ok(data)
}

fn record(data: &[u8]) -> Result<Timeline> {
    let mut tape = Timeline::new(Script::read(data)?)?;
    while !tape.complete() {
        tape.commit(tape.hunt().scripted())?;
    }
    Ok(tape)
}

const STUDIO: &str = "Open-Lotus-Studio";
const LAUNCH: [(&str, &str, &str); 13] = [
    (
        "Play-Emberford",
        "",
        "--look looks/valley frontier play scenes/emberford.json",
    ),
    (
        "Watch-Emberford",
        "",
        "--look looks/valley frontier replay scenes/emberford.run.json",
    ),
    (
        "Play-Cold-Signal",
        "",
        "--look looks/valley frontier play scenes/cold-signal.json",
    ),
    (
        "Watch-Cold-Signal",
        "",
        "--look looks/valley frontier replay scenes/cold-signal.run.json",
    ),
    (
        "Explore-Ridgewater",
        "",
        "--look looks/valley --light day wilds play scenes/ridgewater.json",
    ),
    (
        "Watch-Ridgewater",
        "",
        "--look looks/valley wilds demo scenes/ridgewater.json",
    ),
    ("Play-Bellback", "hunt", "--light dusk hunt"),
    (
        "Watch-Bellback",
        "hunt",
        "--light dusk hunt replay scenes/bellback.tvh",
    ),
    (
        "Cross-Lotus-Bridge",
        "lotus",
        "--light dusk play scenes/lotus.json",
    ),
    (STUDIO, "lotus", "studio launch lotus"),
    ("Explore-Lantern-Tor", "tor", "--light day play"),
    ("Build-Alder-Reach", "camp", "--light dusk camp play --fair"),
    (
        "Watch-Harvest-Fair",
        "camp",
        "--light night camp demo --fair",
    ),
];
pub(super) fn launcher(scene: &str, action: &str, mesh: bool, windows: bool) -> String {
    let mut args = String::new();
    if mesh && !scene.is_empty() {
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
pub(super) fn client(dir: &Path, name: &str) -> Command {
    let mut cmd = Command::new(dir.join(binary(name)));
    cmd.current_dir(dir).stdin(Stdio::null());
    cmd
}
pub(super) fn install(root: &Path, stage: &Path, assets: Assets, studio: bool) -> Result<Value> {
    let mesh = !matches!(assets, Assets::Compact);
    let samples = stage.join("scenes");
    let cameras = stage.join("cameras");
    fs::create_dir(&samples)?;
    fs::create_dir(&cameras)?;
    for file in [
        "emberford.json",
        "ridgewater.json",
        "bellback.json",
        "alder-reach.json",
        "lantern-tor.json",
        "crossfire.json",
        "session.json",
    ] {
        fs::copy(root.join("action/examples").join(file), samples.join(file))?;
    }
    record(&fs::read(samples.join("bellback.json"))?)?.save(&stage.join(TAPE))?;
    for file in ["alder-fair.json", "lotus.json", "islander.json"] {
        fs::copy(root.join("viewer/scenes").join(file), samples.join(file))?;
    }
    for file in [
        "hunt.json",
        "impact.json",
        "camp.json",
        "tor.json",
        "lotus.json",
    ] {
        fs::copy(root.join("viewer/cameras").join(file), cameras.join(file))?;
    }
    for garden in ["tor", "lotus"] {
        let template = format!("scenes/{garden}.studio.json");
        run(client(stage, "taktvale-3d").args(["studio", "new", garden, &template]))?;
    }
    field::install(stage)?;
    for (label, scene, args) in LAUNCH {
        if label == STUDIO && !studio {
            continue;
        }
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
        for scene in ["hunt", "tor", "camp", "lotus"] {
            let file = format!("terrain/{scene}.tvm");
            if scene == "lotus"
                && let Assets::Heron(obj) = &assets
            {
                let path = obj.canonicalize()?;
                ensure!(
                    path.is_file() && path.to_str().is_some(),
                    "Expected a readable OBJ with a UTF-8 path"
                );
                let report: Value = serde_json::from_slice(&run(client(stage, "taktvale-3d")
                    .args(["mesh", "import"])
                    .arg(path)
                    .args(["scenes/islander.json", &file]))?)?;
                let mut verified = verify(stage, scene)?;
                ensure!(
                    report["archive"] == verified,
                    "Imported scenery did not verify"
                );
                verified["sculpture"] = json!({"source_sha256":report["source_sha256"],
                    "plan_sha256":report["plan_sha256"],"geometry":report["import"]});
                info[scene] = verified;
                continue;
            }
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
pub fn exercise(dir: &Path, out: &Path, mesh: bool, studio: bool) -> Result<()> {
    let schema: Value =
        serde_json::from_slice(&run(client(dir, "taktvale-3d").args(["studio", "schema"]))?)?;
    ensure!(
        schema["studio_ui"] == studio,
        "Unexpected studio configuration"
    );
    let ext = if cfg!(windows) { "cmd" } else { "sh" };
    for (label, scene, args) in LAUNCH {
        let path = dir.join(format!("{label}.{ext}"));
        if label == STUDIO && !studio {
            ensure!(!path.try_exists()?, "Unexpected studio launcher");
            continue;
        }
        ensure!(
            fs::read_to_string(&path)? == launcher(scene, args, mesh, cfg!(windows)),
            "Launcher changed for {label}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                fs::metadata(path)?.permissions().mode() & 0o100 != 0,
                "Unexecutable launcher {label}"
            );
        }
    }
    field::exercise(dir, out)?;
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
        client(dir, "taktvale-3d").args(["hunt", "cues", "86", "1"])
    )?)?;
    ensure!(
        cues["frames"][0]["hits"][0]["check"]["candidate"]["damage"] == 42,
        "Missing crown hit"
    );
    let replay: Value = serde_json::from_slice(&run(
        client(dir, "taktvale-party").args(["replay", TAPE, "86"])
    )?)?;
    let again: Value = serde_json::from_slice(&run(
        client(dir, "taktvale-3d").args(["hunt", "cues", "86", "1", "--replay", TAPE])
    )?)?;
    let tape = record(&fs::read(dir.join("scenes/bellback.json"))?)?;
    ensure!(
        again == cues
            && replay["complete"] == true
            && replay["trace"] == tape.digest()
            && replay["frame"]["tick"] == 86,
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
    let route: Value = serde_json::from_slice(&run(client(dir, "taktvale")
        .args(["room3", "run"])
        .stdin(fs::File::open(dir.join("scenes/lotus.json"))?))?)?;
    ensure!(
        route["complete"] == true
            && route["trajectory"]
                == "fada221aee06ef832f175e3d9bf87638c96bac844f691ba4c40887dbe823c02c",
        "Installed garden route diverged"
    );
    let base = "scenes/lotus.studio.json";
    let inspect = |path: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&run(
            client(dir, "taktvale-3d").args(["studio", "inspect", path])
        )?)?)
    };
    let project = inspect(base)?;
    ensure!(
        project["trajectory"] == route["trajectory"]
            && inspect("scenes/tor.studio.json")?["complete"] == true,
        "Studio templates diverged"
    );
    let patch = out.join("test edit.json");
    let file = out.join("test project.json");
    let folder = out.join("test export");
    fs::write(
        &patch,
        serde_json::to_vec(&json!({"version":1,"base":project["revision"],
        "edits":[{"op":"leg","index":2,"leg":{"ticks":43,"x":1,"z":0,"jump":false}}]}))?,
    )?;
    run(client(dir, "taktvale-3d")
        .args(["studio", "apply", base])
        .arg(patch)
        .arg(&file))?;
    let edit: Value = serde_json::from_slice(&run(client(dir, "taktvale-3d")
        .args(["studio", "export"])
        .arg(file)
        .arg(&folder))?)?;
    let missed = client(dir, "taktvale")
        .args(["room3", "run"])
        .stdin(fs::File::open(folder.join("room.json"))?)
        .output()?;
    ensure!(missed.status.code() == Some(3), "Expected a missed goal");
    let check: Value = serde_json::from_slice(&missed.stdout)?;
    ensure!(
        edit["complete"] == false
            && check["complete"] == false
            && edit["trajectory"]
                == "615bb886005a7e60c44f7eafd77ba24c90899b8ddc3bd6e80a3b798906eee527"
            && edit["returns"] == json!([309])
            && edit["trajectory"] == check["trajectory"],
        "Studio route export failed"
    );
    for scene in ["hunt", "camp", "tor", "lotus"] {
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
                if scene.is_empty() {
                    assert_eq!(v, plain);
                } else {
                    assert!(
                        v.contains(&format!("--mesh terrain/{scene}.tvm --cache-mib 24 {args}"))
                    );
                }
                assert!(!plain.contains("--mesh"));
                assert!(plain.contains(args));
                assert_eq!(v.contains("\r\n"), windows);
            }
        }
    }
}
