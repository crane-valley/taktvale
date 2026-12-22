//! A native encounter player with the editable mission and the reference journal.
use super::*;
use taktvale_action::frontier::compose;

const EXE: &str = "taktvale-bellback";
const LAUNCH: [(&str, &str); 5] = [
    ("Start", "watch"),
    ("First Contact", "watch flare"),
    ("Album", "album Album-%RANDOM%-%RANDOM%"),
    ("Contact Zones", "zones flare Zones-%RANDOM%-%RANDOM%.png"),
    ("Watch Original", "watch"),
];

fn script(label: &str, args: &str) -> String {
    let source = if label == "Watch Original" {
        "--save original.json"
    } else {
        "--brief cold-signal.json"
    };
    format!(
        concat!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n",
            "set \"RANDOM=\"\r\n.\\taktvale-bellback.exe --scene dusk.json {} {} >nul\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n"
        ),
        source, args
    )
}

pub(super) fn install(root: &Path, stage: &Path) -> Result<Value> {
    let brief = compose::example().map_err(anyhow::Error::msg)?;
    fs::write(
        stage.join("cold-signal.json"),
        serde_json::to_vec_pretty(&brief)?,
    )?;
    let tape = compose::compose(brief.mission, &brief.sheet)
        .map_err(|e| anyhow::anyhow!("Invalid installed brief: {}", json!(e)))?
        .save;
    fs::write(stage.join("original.json"), serde_json::to_vec(&tape)?)?;
    fs::copy(
        root.join("viewer/bellback/examples/dusk.json"),
        stage.join("dusk.json"),
    )?;
    fs::copy(
        root.join("viewer/examples/playkit/BELLBACK.md"),
        stage.join("START-HERE.md"),
    )?;
    for (name, args) in LAUNCH {
        fs::write(stage.join(format!("{name}.cmd")), script(name, args))?;
    }
    Ok(
        json!({"version":1,"scene":"dusk.json","brief":"cold-signal.json",
        "save":"original.json","trace":tape.trace,"renderer":"d3d12"}),
    )
}

pub(super) fn exercise(dir: &Path) -> Result<()> {
    let query = |args: &[&str]| -> Result<Value> {
        let data = run(payload::client(dir, EXE)
            .args(["--scene", "dusk.json"])
            .args(args)
            .env_remove("TAKTVALE_DXC"))?;
        Ok(serde_json::from_slice(&data)?)
    };
    let plan = query(&["--brief", "cold-signal.json", "plan"])?;
    let hit = query(&["--save", "original.json", "inspect", "flare"])?;
    ensure!(
        plan == query(&["--save", "original.json", "plan"])?
            && hit == query(&["--brief", "cold-signal.json", "inspect", "flare"])?
            && hit["take"] == plan["take"]
            && hit["boundary"] == 964
            && hit["fight"]["boss"]["hp"] == 428
            && hit["checks"][0]["candidate"]["damage"] == 42
            && hit["checks"][0]["result"] == "hit"
            && hit["impacts"][0]["kind"] == "crown"
            && hit["pose"]["vertices"].as_u64().is_some_and(|v| v > 0),
        "Installed rendering inputs diverged"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn separate_stage_and_fresh_destinations() {
        let valid = |args: &[&str]| {
            matches!(
                request(&args.iter().map(OsString::from).collect::<Vec<_>>()),
                Ok((_, Product::Bellback))
            )
        };
        assert!(valid(&["--bellback", "new folder"]));
        assert!(!valid(&["--bellback", "--studio"]));
        assert!(!valid(&["--bellback", "--timber-crossing", "folder"]));
        assert!(!valid(&["--bellback", ""]));
        for (name, args) in LAUNCH {
            let text = script(name, args);
            assert!(text.contains("DisableDelayedExpansion"));
            assert!(text.contains(".\\taktvale-bellback.exe --scene dusk.json "));
            assert_eq!(
                text.contains("--save original.json"),
                name == "Watch Original"
            );
        }
    }
}
