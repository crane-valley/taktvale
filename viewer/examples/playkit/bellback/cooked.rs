//! A binary Cold Signal trip and four independently replaceable views.
use super::*;
use crate::expedition::{TOOL, cook_view, identity, invoke};

const TRIP: &str = "journey.tvx";
const PRESETS: [&str; 4] = ["dusk", "trail", "fighters", "guardian"];

fn launcher(label: &str, args: &str, meta: &Value) -> Result<String> {
    let name = preset(label);
    let view = identity(&meta["views"][name])?;
    let id = identity(meta)?;
    Ok(command(
        &format!("--view {name}.tvv {view} --cooked {TRIP} {id}"),
        args,
    ))
}

pub(crate) fn install(root: &Path, stage: &Path, out: &Path) -> Result<Value> {
    let brief = compose::example().map_err(anyhow::Error::msg)?;
    let path = out.join("Cold Signal.json");
    fs::write(&path, serde_json::to_vec_pretty(&brief)?)?;
    let source = path.to_str().context("Expected a UTF-8 build directory")?;
    let trip = invoke(stage, TOOL, &["cook", "brief", source, TRIP])?;
    let id = identity(&trip)?;
    let check = invoke(stage, TOOL, &["check", "brief", source, TRIP, id])?;
    ensure!(check["matches"] == true, "Cold Signal replay differs");
    let examples = root.join("viewer/bellback/examples");
    let mut views = json!({});
    for name in PRESETS {
        let path = examples.join(format!("{name}.json"));
        views[name] = cook_view(stage, &path, &format!("{name}.tvv"))?;
    }
    // These are optional editing and capture requests, never inputs to watch or play.
    for name in [
        "sweep", "slam", "attack", "recoil", "commit", "evade", "harvest", "gather", "strike",
        "forage",
    ] {
        let file = format!("{name}.json");
        fs::copy(examples.join(&file), stage.join(&file))?;
    }
    let meta = json!({
        "version":2, "product":TRIP, "file_blake3_256":id, "views":views,
        "trace":trip["trace"], "renderer":"d3d12", "tools":[EXE, TOOL]
    });
    for (name, args) in LAUNCH {
        fs::write(
            stage.join(format!("{name}.cmd")),
            launcher(name, args, &meta)?,
        )?;
    }
    fs::copy(
        root.join("viewer/examples/playkit/BELLBACK-COOKED.md"),
        stage.join("START-HERE.md"),
    )?;
    Ok(meta)
}

pub(crate) fn exercise(dir: &Path) -> Result<()> {
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    let meta = &manifest["bellback"];
    let id = identity(meta)?;
    let trip = invoke(dir, TOOL, &["run", TRIP, id])?;
    for (name, args) in LAUNCH {
        ensure!(
            fs::read_to_string(dir.join(format!("{name}.cmd")))? == launcher(name, args, meta)?,
            "Unexpected {name} launcher"
        );
    }
    for (name, shot) in [
        ("dusk", "flare"),
        ("trail", "home"),
        ("fighters", "recoil"),
        ("guardian", "gather-force"),
    ] {
        let filename = format!("{name}.tvv");
        let view_id = identity(&meta["views"][name])?;
        let frame = invoke(
            dir,
            EXE,
            &[
                "--view", &filename, view_id, "--cooked", TRIP, id, "inspect", shot,
            ],
        )?;
        ensure!(
            !dir.join(format!("{name}.json")).exists()
                && frame["take"]["trace"] == trip["trace"]
                && trip["trace"].is_string()
                && trip["trace"] == meta["trace"]
                && frame["boundary"].is_u64(),
            "Installed {name} frame differs"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooked_launchers_pin_only_their_own_view_and_trip() -> Result<()> {
        let args = ["--bellback-cooked", "New kit"].map(std::ffi::OsString::from);
        let (_, product) = request(&args)?;
        assert!(matches!(product, Product::CookedBellback));
        let mut data = json!({"file_blake3_256":"bf".repeat(32), "views":{}});
        for (i, name) in PRESETS.iter().enumerate() {
            data["views"][*name] = json!({"file_blake3_256":format!("{i:02}").repeat(32)});
        }
        for (label, args) in LAUNCH {
            let line = launcher(label, args, &data)?;
            let name = preset(label);
            let id = identity(&data["views"][name])?;
            assert!(line.contains(&format!(
                "--view {name}.tvv {id} --cooked journey.tvx {}",
                identity(&data)?
            )));
            assert!(!line.contains("--scene"));
            assert!(!line.contains("--brief"));
            assert!(!line.contains("--save"));
        }
        data["views"]["dusk"]["file_blake3_256"] = json!("a&".repeat(32));
        assert!(launcher("Start", "watch", &data).is_err());
        Ok(())
    }
}
