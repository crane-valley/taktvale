use super::{fs, payload, run};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

const EXE: &str = "taktvale-crossing";
const TRACE: &str = "28642adb26d5ee1a2a7adfff5edbb536e4ac7fc00bec2834acf4ffb61a944907";
const EXAMPLE: [&str; 4] = ["--scene", "scene.json", "--plan", "crossing.json"];
const HEARTH_TRACE: &str = "41305cdc886f4966bf775704ad3d7d70feee8a06071832c7d9ee1efac735c1a0";
const RELAY_TRACE: &str = "1a66f434e034f3c8af709865c06de00b28d39a994830c491067ce49738140847";
const CEDAR_TRACE: &str = "57435b54c4ca3609c9cd7e8d162c8aff89c224f8ab4dbe2c9e90a02b458b41dd";
const COMPOSED_TRACE: &str = "822b1c4cc60bb86c3ba9f04772af16b25d8c858a8cda48da54891cd37aa159f9";
const WATCH_TRACE: &str = "fe3443cd20c10ec6886b8edb6996182365d9adf67afbf720b65a11f2ab7ad087";
const SHORTCUTS: [(&str, &str); 16] = [
    (
        "Resume Cedar",
        "play --world Cedar58 --resume --seat 1 --save Delivery-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Team Photo",
        "shot 58 Team-%RANDOM%-%RANDOM%.png --world Cedar58 --scene TeamCamera.json --samples 4 --clean",
    ),
    (
        "Storyboard",
        "storyboard --project Watch --acting Watch/acting.json --shots Watch/shots.json --samples 4 --out Storyboard-%RANDOM%-%RANDOM%",
    ),
    (
        "Hollow Watch",
        "play --project Watch --acting Watch/acting.json --start 110 --save Watch-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Wave Photo",
        "shot 172 Wave-%RANDOM%-%RANDOM%.png --plan Watch/plan.json --scene Watch/portrait.json --acting Watch/acting.json --samples 4 --clean",
    ),
    (
        "Watch Team",
        "play --plan Team.json --scene Cedar/scene.json --save Team-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Cedar Run",
        "play --project Cedar --host player --save Cedar-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Carry Photo",
        "shot 58 Timber-%RANDOM%-%RANDOM%.png --project Cedar --focus 1 --distance 2.7 --samples 4 --clean",
    ),
    (
        "Frostbank",
        "play --project Frostbank --host player --save Relay-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Host Hearth",
        "host 37831 4 --scene dusk.json --plan hearth.json --guide --background-fps 5 --save Host-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Join Hearth",
        "join 37831 4 --scene dusk.json --plan hearth.json --guide --background-fps 5 --save Guest-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Hearth Photo",
        "shot 70 Glow-%RANDOM%-%RANDOM%.png --scene dusk.json --plan hearth.json --focus hearth --distance 4.8 --clean --samples 4",
    ),
    (
        "Hearth",
        "play --scene dusk.json --plan hearth.json --host player --save Hearth-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Start",
        "play --scene scene.json --plan crossing.json --host player",
    ),
    (
        "Practice",
        "play --scene scene.json --practice --save Take-%RANDOM%-%RANDOM%.json",
    ),
    (
        "Photo",
        "shot 74 Route-%RANDOM%-%RANDOM%.png --path --scene scene.json --plan crossing.json",
    ),
];

fn script(args: &str) -> String {
    format!(
        concat!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n",
            "set \"RANDOM=\"\r\n.\\taktvale-crossing.exe {}\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n"
        ),
        args
    )
}

fn starter(
    stage: &Path,
    name: &str,
    preset: &[&str],
    trace: &str,
    boundary: u32,
) -> Result<(Value, Value)> {
    let data = run(payload::client(stage, EXE)
        .args(["init", name])
        .args(preset)
        .env_remove("TAKTVALE_DXC"))?;
    let project: Value = serde_json::from_slice(&data)?;
    ensure!(
        project["trace_sha256"] == trace,
        "Unexpected {name} starter"
    );
    let survey: Value = serde_json::from_slice(&run(payload::client(stage, EXE)
        .args([
            "survey",
            &boundary.to_string(),
            "--project",
            name,
            "--svg",
            &format!("{name}.svg"),
        ])
        .env_remove("TAKTVALE_DXC"))?)?;
    ensure!(
        survey["plan_sha256"] == project["plan_sha256"] && survey["survey"]["boundary"] == boundary,
        "Unexpected {name} survey"
    );
    Ok((project, survey))
}

pub(super) fn install(root: &Path, stage: &Path) -> Result<Value> {
    fs::copy(
        root.join("viewer/timber-crossing/scene.json"),
        stage.join("scene.json"),
    )?;
    fs::copy(
        root.join("action/examples/timber-crossing.json"),
        stage.join("crossing.json"),
    )?;
    fs::copy(
        root.join("viewer/timber-crossing/dusk.json"),
        stage.join("dusk.json"),
    )?;
    fs::copy(
        root.join("action/examples/crossing-hearth.json"),
        stage.join("hearth.json"),
    )?;
    fs::write(
        stage.join("START-HERE.md"),
        include_str!("TIMBER-CROSSING.md"),
    )?;
    let (project, survey) = starter(stage, "Frostbank", &[], RELAY_TRACE, 186)?;
    ensure!(
        survey["trace_sha256"] == RELAY_TRACE && survey["success"] == true,
        "Unexpected Frostbank route"
    );
    let (cedar, loads) = starter(stage, "Cedar", &["--cedar"], CEDAR_TRACE, 58)?;
    ensure!(
        loads["state"]["hauling"]["carried"] == json!([4, 0, 4, 0])
            && loads["state"]["supplies"]["timber"] == 0,
        "Unexpected Cedar Run loads"
    );
    fs::copy(
        root.join("action/examples/cedar-ownership.json"),
        stage.join("Placement.json"),
    )?;
    let transfer: Value = serde_json::from_slice(&run(payload::client(stage, EXE)
        .args([
            "handoff",
            "57",
            "--project",
            "Cedar",
            "--placement",
            "Placement.json",
            "--svg",
            "Handoff.svg",
        ])
        .env_remove("TAKTVALE_DXC"))?)?;
    ensure!(
        transfer["index"]["first_loaded"] == 57
            && transfer["moved"] == json!([1, 3])
            && transfer["after"]["carried"] == 8
            && transfer["crossing_trace"] == loads["trace_sha256"],
        "Unexpected Cedar Run transfer"
    );
    let camp: Value = serde_json::from_slice(&run(payload::client(stage, EXE)
        .args([
            "world",
            "save",
            "58",
            "Cedar58",
            "--project",
            "Cedar",
            "--placement",
            "Placement.json",
            "--storage-metres",
            "1",
        ])
        .env_remove("TAKTVALE_DXC"))?)?;
    ensure!(
        camp["state"]["crossing"]["trace_sha256"] == loads["trace_sha256"]
            && camp["state"]["tip"] == transfer["after"]["tip"]
            && camp["storage"]["index_sha256"].is_string(),
        "Packaged world differs from the handoff"
    );
    let mut camera: Value = serde_json::from_slice(&fs::read(stage.join("Cedar/scene.json"))?)?;
    camera["camera"]["azimuth"] = json!(161);
    camera["camera"]["elevation"] = json!(24);
    camera["camera"]["distance"] = json!(5.55);
    camera["camera"]["target_offset"] = json!([-1.05, 0.54, -0.07]);
    fs::write(
        stage.join("TeamCamera.json"),
        serde_json::to_vec_pretty(&camera)?,
    )?;
    run(payload::client(stage, EXE)
        .args(["brief", "Tasks.json"])
        .env_remove("TAKTVALE_DXC"))?;
    let compiled: Value = serde_json::from_slice(&run(payload::client(stage, EXE)
        .args(["compose", "Tasks.json", "--out", "Team.json"])
        .env_remove("TAKTVALE_DXC"))?)?;
    ensure!(
        compiled["success"] == true && compiled["trace_sha256"] == COMPOSED_TRACE,
        "Unexpected team guide"
    );
    let (watch, circle) = starter(stage, "Watch", &["--watch"], WATCH_TRACE, 110)?;
    for (name, args) in SHORTCUTS {
        fs::write(stage.join(format!("{name}.cmd")), script(args))?;
    }
    Ok(json!({
        "version":1,"scene":"scene.json","plan":"crossing.json","renderer":"d3d12",
        "hearth":{"plan":"hearth.json","scene":"dusk.json"},
        "project":project,"survey":survey["svg"],
        "cedar":{"project":cedar,"survey":loads["svg"],"placement":"Placement.json","handoff":transfer["svg"],"world":"Cedar58","receipt":camp["storage"],"camera":"TeamCamera.json"},
        "composition":{"brief":"Tasks.json","plan":"Team.json","trace_sha256":COMPOSED_TRACE},
        "watch":{"project":watch,"survey":circle["svg"],"acting":"Watch/acting.json","portrait":"Watch/portrait.json","shots":"Watch/shots.json"}
    }))
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let query = |args: &[&str]| -> Result<Value> {
        let mut cmd = payload::client(dir, EXE);
        let data = run(cmd.args(args).env_remove("TAKTVALE_DXC"))?;
        Ok(serde_json::from_slice(&data)?)
    };
    let project = out.join("my relay");
    let folder = project.to_str().context("Expected Unicode project path")?;
    let fresh = query(&["init", folder])?;
    let audit = query(&["audit", "--project", folder])?;
    ensure!(
        audit == query(&["audit", "--project", "Frostbank"])?
            && audit["trace_sha256"] == RELAY_TRACE
            && audit["success"] == true
            && audit["audit"]["checked"] == 186
            && fresh["files"]
                .as_array()
                .is_some_and(|files| files.len() == 4)
            && fs::read(project.join("plan.schema.json"))?
                == fs::read(dir.join("Frostbank/plan.schema.json"))?,
        "Installed project differs from a fresh guide"
    );
    let preview = out.join("fresh route.svg");
    let survey = query(&[
        "survey",
        "186",
        "--project",
        folder,
        "--svg",
        preview.to_str().context("Expected Unicode map path")?,
    ])?;
    ensure!(
        survey["trace_sha256"] == audit["trace_sha256"]
            && survey["survey"]["first_arrival_boundary"]
                == audit["audit"]["first_arrival_boundary"]
            && fs::read(&preview)? == fs::read(dir.join("Frostbank.svg"))?,
        "Installed survey differs from a fresh guide"
    );
    let cedar = query(&["audit", "--project", "Cedar"])?;
    let loads = query(&["probe", "58", "--project", "Cedar"])?;
    let map = out.join("timber route.svg");
    let survey = query(&[
        "survey",
        "58",
        "--cedar",
        "--svg",
        map.to_str().context("Expected Unicode haul path")?,
    ])?;
    ensure!(
        cedar == query(&["audit", "--cedar"])?
            && cedar["trace_sha256"] == CEDAR_TRACE
            && cedar["success"] == true
            && loads["depot_px"].is_array()
            && loads["session"]["replay"]["state"]["hauling"]["carried"] == json!([4, 0, 4, 0])
            && loads["session"]["replay"]["trace_sha256"] == survey["trace_sha256"]
            && fs::read(map)? == fs::read(dir.join("Cedar.svg"))?,
        "Installed hauling project differs from the guide"
    );
    let handoff = out.join("loaded transfer.svg");
    let receipt = query(&[
        "handoff",
        "57",
        "--svg",
        handoff.to_str().context("Expected Unicode transfer path")?,
    ])?;
    let installed = query(&[
        "handoff",
        "57",
        "--project",
        "Cedar",
        "--placement",
        "Placement.json",
    ])?;
    ensure!(
        installed["after"] == receipt["after"]
            && installed["crossing_trace"] == survey["trace_sha256"]
            && fs::read(handoff)? == fs::read(dir.join("Handoff.svg"))?,
        "Installed transfer differs from the built-in guide"
    );
    let camp = query(&["world", "inspect", "Cedar58"])?;
    let index = camp["storage"]["index_sha256"]
        .as_str()
        .context("Missing world receipt")?;
    let near = query(&["world", "watch", "Cedar58", index, "1", "2", "0"])?;
    let team = query(&[
        "probe",
        "58",
        "--world",
        "Cedar58",
        "--scene",
        "TeamCamera.json",
    ])?;
    let file = out.join("cedar start.json");
    let path = file.to_str().context("Expected Unicode recording path")?;
    query(&["world", "export", "Cedar58", path])?;
    ensure!(
        camp["state"]["tip"] == installed["after"]["tip"]
            && near["boundary"] == 58
            && near["read_pages"] == 1
            && team["session"]["replay"] == loads["session"]["replay"]
            && team == query(&["probe", "58", "--take", path, "--scene", "TeamCamera.json"])?
            && team["players_px"]
                .as_array()
                .is_some_and(|px| px.len() == 4 && px.iter().all(Value::is_array)),
        "Installed world, observer or camera mismatch"
    );
    let built = query(&["compose", "Tasks.json"])?;
    let replay = query(&["audit", "--plan", "Team.json"])?;
    ensure!(
        built["composition"]["problem"].is_null()
            && built["composition"]["stages"][1]["hauling"]["carried"] == json!([4, 0, 4, 0])
            && replay["trace_sha256"] == COMPOSED_TRACE
            && replay["success"] == true
            && built["plan_sha256"] == replay["plan_sha256"]
            && built["trace_sha256"] == replay["trace_sha256"],
        "Installed team assignments did not reproduce the recorded turns"
    );
    let watch = query(&["compose", "Watch/tasks.json"])?;
    let group = query(&[
        "probe",
        "110",
        "--project",
        "Watch",
        "--acting",
        "Watch/acting.json",
    ])?;
    let portrait = query(&[
        "probe",
        "172",
        "--plan",
        "Watch/plan.json",
        "--scene",
        "Watch/portrait.json",
        "--acting",
        "Watch/acting.json",
    ])?;
    let guide = query(&["probe", "172", "--project", "Watch"])?;
    ensure!(
        watch["trace_sha256"] == WATCH_TRACE
            && group["poses"][0]["gesture"] == "warm"
            && portrait["poses"][0]["gesture"] == "wave"
            && portrait["poses"][0]["reach"] == 1.0
            && portrait["poses"][1]["face"] == "joy"
            && portrait["session"] == guide["session"]
            && guide.get("poses").is_none(),
        "Unexpected watch performance"
    );
    let cuts = query(&[
        "storyboard",
        "--project",
        "Watch",
        "--acting",
        "Watch/acting.json",
        "--shots",
        "Watch/shots.json",
    ])?;
    ensure!(
        cuts["trace_sha256"] == WATCH_TRACE
            && cuts["outcome"] == "complete"
            && cuts["shots"][3]["tick"] == 110
            && cuts["shots"][3]["poses"] == group["poses"]
            && cuts["shots"][4]["tick"] == 172
            && cuts["shots"][4]["poses"] == portrait["poses"]
            && cuts["shots"][5]["state"]["arrived"] == true,
        "Unexpected camp storyboard"
    );
    let demo = |args: &[&str]| query(&[args, &EXAMPLE].concat());
    let full = demo(&["probe", "180"])?;
    ensure!(
        full["session"]["replay"]["trace_sha256"] == TRACE
            && full["session"]["replay"]["success"] == true,
        "Unexpected sample replay"
    );
    let hearth = query(&[
        "probe",
        "180",
        "--scene",
        "dusk.json",
        "--plan",
        "hearth.json",
    ])?;
    ensure!(
        hearth["session"]["replay"]["trace_sha256"] == HEARTH_TRACE
            && hearth["session"]["replay"]["success"] == true
            && hearth["hearth_px"].is_array(),
        "Unexpected hearth replay"
    );
    let image = out.join("installed route.png");
    let picture = demo(&[
        "shot",
        "74",
        image.to_str().context("Expected Unicode image path")?,
        "--path",
    ])?;
    ensure!(
        picture["graphics"]["warnings"] == 0
            && picture["session"]["tick"] == 74
            && picture["session"]["route"]
                .as_array()
                .is_some_and(|r| !r.is_empty())
            && fs::read(image)?.starts_with(b"\x89PNG\r\n\x1a\n"),
        "Capture failed"
    );
    let trace = demo(&["profile", "73", "2"])?;
    ensure!(
        trace["mode"] == "synchronous_offscreen"
            && trace["frames"][1]["tick"] == 74
            && trace["frames"][1]["gpu"]["resolve_ns"] == 0
            && trace["session"]["replay"] == picture["session"]["replay"],
        "Profile differs from capture"
    );
    let take = out.join("installed take.json");
    let path = take.to_str().context("Expected Unicode take path")?;
    let acted = demo(&["smoke", "--host", "player", "--seat", "1", "--save", path])?;
    ensure!(
        acted["graphics"]["warnings"] == 0
            && acted["display"]["frames"] == 10
            && acted["session"]["traffic"]["guest_checks"] == 30
            && acted["session"]["replay"]["state"]["supplies"]["felled_by"] == 2,
        "Unexpected player take"
    );
    let replay = query(&["probe", "10", "--take", path])?;
    ensure!(
        acted["session"]["replay"] == replay["session"]["replay"],
        "Take did not replay"
    );
    let resumed = query(&["smoke", "--host", "dedicated", "--take", path, "--resume"])?;
    ensure!(
        resumed["session"]["tick"] == 20
            && resumed["session"]["traffic"]["guest_checks"] == 40
            && resumed["graphics"]["warnings"] == 0,
        "Take did not resume"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Product;
    use super::*;
    use std::ffi::OsString;
    fn check(args: &[&str]) -> bool {
        matches!(
            super::super::request(&args.iter().map(OsString::from).collect::<Vec<_>>()),
            Ok((_, Product::Crossing))
        )
    }
    #[test]
    fn require_an_independent_output_folder() {
        assert!(check(&["--timber-crossing", "new kit"]));
        for args in [
            &["--timber-crossing"][..],
            &["--timber-crossing", "--studio"],
            &["--timber-crossing", "wrong", "out"],
            &["--studio", "--timber-crossing", "out"],
        ] {
            assert!(!check(args));
        }
        for (_, args) in SHORTCUTS {
            let launch = script(args);
            assert!(launch.contains("DisableDelayedExpansion"));
            assert!(launch.contains(".\\taktvale-crossing.exe "));
            assert!(!launch.contains("unlimited"));
        }
    }
}
