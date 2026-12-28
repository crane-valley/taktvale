//! The player verifies the trip and the view independently.
use super::*;
use std::ffi::OsStr;

const PLAYER: &str = "taktvale-bellback";
pub(super) const TOOL: &str = "taktvale-expedition";
const GAME: &str = "journey.tvx";
pub(super) const VIEW: &str = "scene.tvv";

#[derive(Debug, Eq, PartialEq)]
enum Kind {
    Document(&'static str),
    Cooked(String),
}

pub(super) struct Source {
    kind: Kind,
    input: PathBuf,
    scene: PathBuf,
}

pub(super) fn invoke(dir: &Path, exe: &str, args: &[&str]) -> Result<Value> {
    let mut command = payload::client(dir, exe);
    command.env_remove("TAKTVALE_DXC").args(args);
    if exe == TOOL {
        // The headless cooker also returns structured diagnostics on failure.
        let output = command.output()?;
        let report: Value = serde_json::from_slice(&output.stdout)
            .with_context(|| format!("Missing {TOOL} report ({})", output.status))?;
        ensure!(
            output.status.success(),
            "{TOOL} failed with {}. {report}",
            output.status
        );
        return Ok(report);
    }
    Ok(serde_json::from_slice(&run(&mut command)?)?)
}

pub(super) fn cook_view(dir: &Path, source: &Path, file: &str) -> Result<Value> {
    let path = source.to_str().context("Expected a UTF-8 scene path")?;
    let mut view = invoke(dir, PLAYER, &["scene", "cook", path, file])?;
    ensure!(view["format"] == "TVVIEW01", "Unexpected scene product");
    let id = identity(&view)?;
    let report = invoke(dir, PLAYER, &["scene", "inspect", file, id])?;
    ensure!(identity(&report)? == id, "Unexpected cooked view identity");
    view["file"] = json!(file);
    Ok(view)
}

fn player(dir: &Path, id: &str, view_id: &str, args: &[&str]) -> Result<Value> {
    let mut prefix = vec!["--cooked", GAME, id, "--view", VIEW, view_id];
    prefix.extend_from_slice(args);
    invoke(dir, PLAYER, &prefix)
}

pub(super) fn identity(data: &Value) -> Result<&str> {
    let id = data["file_blake3_256"]
        .as_str()
        .context("Missing expedition ID")?;
    canonical_id(id)
}

pub(super) fn canonical_id(id: &str) -> Result<&str> {
    ensure!(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
        "Invalid expedition ID"
    );
    Ok(id)
}

fn launcher(data: &Value, play: bool) -> Result<String> {
    let id = identity(data)?;
    let view = identity(&data["view"])?;
    let prepare = if play {
        concat!(
            "set \"RANDOM=\"\r\n",
            "set \"out=Play-%RANDOM%-%RANDOM%.json\"\r\n",
            "if exist \"%out%\" exit /b 1\r\n",
            "echo Saving to %out%\r\n",
        )
    } else {
        ""
    };
    let mode = if play { "play \"%out%\"" } else { "watch" };
    Ok(format!(
        concat!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n",
            "{}",
            ".\\taktvale-bellback.exe --cooked journey.tvx {} --view scene.tvv {} {} >nul\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n",
        ),
        prepare, id, view, mode
    ))
}

fn agree(summary: &Value, plan: &Value) -> Result<()> {
    let take = &plan["take"];
    ensure!(
        plan["scene"]["expedition"] == true,
        "Select a full expedition scene"
    );
    ensure!(
        summary["tick"].is_u64()
            && summary["tick"] == take["expedition_end"]
            && ["mission", "state", "trace"]
                .iter()
                .all(|&key| summary[key].is_string() && summary[key] == take[key])
            && summary["world"] == take["world"],
        "Simulation and player disagree"
    );
    Ok(())
}

impl Source {
    pub fn new(
        kind: &OsStr,
        input: PathBuf,
        id: &[std::ffi::OsString],
        scene: PathBuf,
    ) -> Result<Self> {
        let kind = match (kind.to_str(), id) {
            (Some("mission"), []) => Kind::Document("mission"),
            (Some("brief"), []) => Kind::Document("brief"),
            (Some("save"), []) => Kind::Document("save"),
            (Some("cooked"), [expected]) => {
                Kind::Cooked(canonical_id(expected.to_str().context("Invalid ID")?)?.to_owned())
            }
            _ => bail!("{USAGE}"),
        };
        Ok(Self { kind, input, scene })
    }

    fn prepare(&self, stage: &Path) -> Result<Value> {
        ensure!(
            self.input.is_file(),
            "Expected an expedition document or product"
        );
        match &self.kind {
            Kind::Document(kind) => {
                let input = self.input.canonicalize()?;
                let source = input.to_str().context("Expected a UTF-8 document path")?;
                let receipt = invoke(stage, TOOL, &["cook", kind, source, GAME])?;
                let id = identity(&receipt)?;
                let check = invoke(stage, TOOL, &["check", kind, source, GAME, id])?;
                ensure!(check["matches"] == true, "Expedition replay differs");
                Ok(receipt)
            }
            Kind::Cooked(id) => {
                let schema = invoke(stage, TOOL, &["schema"])?;
                let limit = schema["max_product_bytes"]
                    .as_u64()
                    .context("Missing file limit")?;
                let bytes = payload::bounded(&self.input, u32::try_from(limit)?)?;
                fs::write(stage.join(GAME), bytes)?;
                let mut receipt = invoke(stage, TOOL, &["run", GAME, id])?;
                receipt["file_blake3_256"] = json!(id);
                Ok(receipt)
            }
        }
    }

    pub fn install(&self, root: &Path, stage: &Path) -> Result<Value> {
        let view = payload::scene(&self.scene)?;
        let mut result = self.prepare(stage)?;
        fs::write(stage.join("scene.json"), view)?;
        result["view"] = cook_view(stage, Path::new("scene.json"), VIEW)?;
        let id = identity(&result)?;
        let view_id = identity(&result["view"])?;
        agree(&result, &player(stage, id, view_id, &["plan"])?)?;
        fs::copy(
            root.join("viewer/examples/playkit/EXPEDITION.md"),
            stage.join("README.md"),
        )?;
        fs::write(stage.join("Start.cmd"), launcher(&result, false)?)?;
        fs::write(stage.join("Play.cmd"), launcher(&result, true)?)?;
        Ok(json!({
            "product":GAME,"scene":"scene.json","view":result["view"],"file_blake3_256":id,"ticks":result["tick"],
            "mission":result["mission"],"state":result["state"],"trace":result["trace"],
            "watch":"Start.cmd","play":"Play.cmd","tools":[PLAYER,TOOL]
        }))
    }
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    let meta = &manifest["expedition"];
    let id = identity(meta)?;
    for (name, play) in [("Start.cmd", false), ("Play.cmd", true)] {
        ensure!(
            fs::read_to_string(dir.join(name))? == launcher(meta, play)?,
            "Unexpected launcher"
        );
    }
    let run = invoke(dir, TOOL, &["run", GAME, id])?;
    let view_id = identity(&meta["view"])?;
    let plan = player(dir, id, view_id, &["plan"])?;
    agree(&run, &plan)?;
    ensure!(
        run["tick"] == meta["ticks"]
            && ["mission", "state", "trace"]
                .iter()
                .all(|&key| run[key] == meta[key]),
        "Unexpected installed game"
    );
    let end = run["tick"].to_string();
    for t in ["0", end.as_str()] {
        player(dir, id, view_id, &["inspect", t])?;
    }
    let save = out.join("Exported save.json");
    let saved = save.to_str().context("Expected a UTF-8 save path")?;
    invoke(dir, TOOL, &["export", GAME, id, saved])?;
    let legacy = invoke(
        dir,
        PLAYER,
        &["--save", saved, "--scene", "scene.json", "plan"],
    )?;
    ensure!(legacy == plan, "Exported save changes the playback plan");
    let copy = out.join("Recooked.tvx");
    let fresh = copy.to_str().context("Expected a UTF-8 product path")?;
    let rebuilt = invoke(dir, TOOL, &["cook", "save", saved, fresh])?;
    ensure!(
        identity(&rebuilt)? == id && hash(&copy)? == hash(&dir.join(GAME))?,
        "Cook from exported save changed the installed game"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn select_one_document_and_a_separate_scene() {
        let args = |kind: &str, scene: &str| {
            [
                "--expedition",
                kind,
                "chapter save.json",
                "--scene",
                scene,
                "new kit",
            ]
            .map(OsString::from)
        };
        for kind in ["mission", "brief", "save"] {
            let input = args(kind, "high tide.json");
            let (out, mode) = request(&input).unwrap();
            assert_eq!(out, Path::new("new kit"));
            assert!(mode.native());
            let Product::Expedition(src) = mode else {
                panic!("expected a cooked expedition")
            };
            assert!(matches!(src.kind,Kind::Document(s) if s==kind));
            assert_eq!(src.scene, Path::new("high tide.json"));
            assert!(request(&input[..5]).is_err());
        }
        for bad in [
            args("script", "s"),
            args("", "s"),
            args("save", "--mesh"),
            args("brief", ""),
        ] {
            assert!(request(&bad).is_err());
        }
    }

    #[test]
    fn a_cooked_input_requires_one_trusted_build_id() {
        let id = "8f".repeat(32);
        let mut input = [
            "--expedition",
            "cooked",
            "demo.tvx",
            &id,
            "--scene",
            "scene.json",
            "Output",
        ]
        .map(OsString::from);
        let (_, mode) = request(&input).unwrap();
        let Product::Expedition(src) = mode else {
            panic!("expected an expedition")
        };
        assert_eq!(src.kind, Kind::Cooked(id));
        input[1] = "mission".into();
        assert!(request(&input).is_err());
        input[1] = "cooked".into();
        input[3] = "BAD".into();
        assert!(request(&input).is_err());
        let mut input = input.to_vec();
        input.remove(3);
        assert!(request(&input).is_err());
    }

    #[test]
    fn launchers_accept_only_a_canonical_id() {
        let id = "0123456789abcdef".repeat(4);
        let view = "b0".repeat(32);
        let data = json!({"file_blake3_256":id,"view":{"file_blake3_256":view},"title":"SHOULD_NOT_APPEAR"});
        for play in [false, true] {
            let text = launcher(&data, play).unwrap();
            assert!(!text.contains("SHOULD_NOT_APPEAR"));
            assert_eq!(text.matches(&id).count(), 1);
            assert!(text.contains(&format!("--view scene.tvv {view} ")));
            assert!(!text.contains("scene.json"));
            assert!(text.contains("DisableDelayedExpansion"));
            assert_eq!(text.contains("play \"%out%\""), play);
            assert_eq!(text.contains("watch"), !play);
            assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
        }
        for bad in [
            "a".repeat(63),
            "a".repeat(65),
            id.to_uppercase(),
            format!("{}&", "0".repeat(63)),
        ] {
            for (trip, view) in [(&bad, &view), (&id, &bad)] {
                let data = json!({"file_blake3_256":trip,"view":{"file_blake3_256":view}});
                assert!(launcher(&data, false).is_err());
            }
        }
    }

    #[test]
    fn plan_must_match_the_simulation_and_epoch() {
        let run =
            json!({"mission":"m","state":"s","trace":"t","world":{"first_tick":"123"},"tick":0});
        let mut plan = json!({"scene":{"expedition":true},"take":run});
        assert!(agree(&run, &plan).is_err());
        plan["take"]["expedition_end"] = json!(0);
        agree(&run, &plan).unwrap();
        plan["take"]["world"]["first_tick"] = json!("124");
        assert!(agree(&run, &plan).is_err());
        plan["scene"]["expedition"] = json!(false);
        plan["take"]["world"] = run["world"].clone();
        assert!(agree(&run, &plan).is_err());
    }
}
