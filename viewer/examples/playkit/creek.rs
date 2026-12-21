//! Assemble only the known forest library and its offline Windows player.
use super::*;
use payload::client;

const PACK: &str = "fir-creek.tvf";
const BYTES: u64 = 540_542_528;
const PIN: &str = "b359a80a04db5ecd42e587828d23e5ec1d4af96bf3c4ca985ccfbbad5b9a3860";
const SCENE: &str = "scene.json";
const EFFECTS: &str = "fire.json";
const DISPLAY: &str = "display.json";
const SETTINGS: &str = "{\n  \"version\": 1,\n  \"fps\": 60\n}\n";
const ENTRY: [&str; 5] = ["--effects", EFFECTS, "creek", "--scene", SCENE];
const SHORTCUTS: [(&str, &str, &str); 4] = [
    ("Start", "", "play"),
    ("Tour", "", "tour"),
    ("Night", "--light night ", "tour"),
    ("Lean", "--quality lean ", "play"),
];

pub(super) fn check_source(path: &Path) -> Result<()> {
    let info = fs::symlink_metadata(path)?;
    ensure!(
        info.is_file() && info.len() == BYTES && hash(path)? == PIN,
        "Expected the pinned CC0 Fir Creek pack"
    );
    Ok(())
}

fn launches() -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for (label, extra, mode) in SHORTCUTS {
        let action = format!(
            "{extra}{} --display {DISPLAY} {mode} {PACK}",
            ENTRY.join(" ")
        );
        files.insert(
            format!("{label}.cmd"),
            payload::launcher("", &action, false, true),
        );
    }
    let shoot = format!(
        concat!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n",
            "set \"RANDOM=\"\r\nset \"album=Album-%RANDOM%-%RANDOM%\"\r\n",
            ".\\taktvale-3d.exe {} --size 1080 album {} \"%album%\"\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n",
            ".\\taktvale-3d.exe creek check \"%album%\"\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n",
            "echo Open %album%\\REPORT.md to view the photographs.\r\npause\r\n"
        ),
        ENTRY.join(" "),
        PACK
    );
    files.insert("Shoot.cmd".into(), shoot);
    files
}

fn credits() -> Result<String> {
    let (_, list) = include_str!("../../../docs/forest-pack.md")
        .split_once("## Credits and terms")
        .context("Missing forest credits")?;
    Ok(format!("# Fir Creek art{list}"))
}

pub(super) fn install(root: &Path, stage: &Path, pack: &Path) -> Result<Value> {
    let path = stage.join(PACK);
    fs::copy(pack, &path)?;
    check_source(&path)?;
    fs::copy(root.join("viewer/scenes/fir-creek.json"), stage.join(SCENE))?;
    fs::copy(
        root.join("viewer/effects/fir-creek.json"),
        stage.join(EFFECTS),
    )?;
    fs::write(stage.join(DISPLAY), SETTINGS)?;
    fs::write(stage.join("START-HERE.md"), include_str!("FIR-CREEK.md"))?;
    fs::write(stage.join("ART.md"), credits()?)?;
    fs::write(stage.join("CC0-1.0.txt"), include_str!("CC0-1.0.txt"))?;
    for (name, body) in launches() {
        fs::write(stage.join(name), body)?;
    }
    Ok(
        json!({"format":1,"pack":PACK,"bytes":BYTES,"sha256":PIN,"scene":SCENE,"effects":EFFECTS,"display":DISPLAY}),
    )
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let query = |prefix: &[&str], args: &[&str]| -> Result<Value> {
        Ok(serde_json::from_slice(&run(client(dir, "taktvale-3d")
            .args(prefix)
            .args(args))?)?)
    };
    let local = |args: &[&str]| query(&ENTRY, args);
    for (name, body) in launches() {
        ensure!(
            fs::read_to_string(dir.join(name))? == body,
            "Unexpected launcher"
        );
    }
    ensure!(
        fs::read_to_string(dir.join(DISPLAY))? == SETTINGS,
        "Unexpected presentation settings"
    );
    let verified = local(&["validate", PACK])?;
    let inspected = local(&["inspect", PACK])?;
    let default = query(&["creek"], &["validate"])?;
    let walk = &inspected["walk"];
    ensure!(
        verified["scene"] == default
            && inspected["scene"] == default
            && verified["pack"]["pack"] == inspected["directory_sha256"]
            && verified["pack"]["bytes"] == BYTES
            && verified["placements"] == inspected["instances"]
            && walk["overlapping_ticks"] == 0
            && default["cameras"].as_array().is_some_and(|v| v.len() == 12),
        "Unexpected forest or obstructed walk"
    );
    let installed = query(&["--effects", EFFECTS], &["effects", "profile"])?;
    ensure!(
        installed == serde_json::from_slice::<Value>(&fs::read(dir.join(EFFECTS))?)?,
        "Fire profile changed"
    );
    let temp = out.join("light test.json");
    let path = temp.to_str().context("Output path must be UTF-8")?;
    let field = "/sky/sun_degrees/0";
    let changed = local(&["set", field, "24", path])?;
    ensure!(
        changed["changes"] == json!([{"path":field,"before":-18.0,"after":24.0}])
            && changed["changes"] == local(&["diff", path])?["changes"],
        "Unexpected edit"
    );
    let restored = query(&["creek", "--scene", path], &["set", field, "-18"])?;
    ensure!(restored == local(&["profile"])?, "Edit did not round trip");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forest_is_separate_from_the_default_kit() {
        let parse = |parts: &[&str]| {
            let args = parts
                .iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>();
            request(&args).map(|(p, k)| (p.to_owned(), k))
        };
        for parts in [
            &["--fir-creek"][..],
            &["--fir-creek", "missing"],
            &["--fir-creek", "", "kit"],
            &["--fir-creek", "file", "--mesh"],
            &["--studio", "--fir-creek", "a", "b"],
            &["--mesh", "--fir-creek", "a", "b"],
            &["--fir-creek", "--mesh", "a", "b"],
        ] {
            assert!(parse(parts).is_err());
        }
        let (dest, mode) = parse(&["--fir-creek", "my pack.tvf", "my kit"]).unwrap();
        assert_eq!(dest, Path::new("my kit"));
        assert!(matches!(mode,Product::Forest(p) if p==Path::new("my pack.tvf")));
        assert!(check_source(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
        assert!(
            check_source(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("Cargo.toml")
                    .as_path()
            )
            .is_err()
        );
    }
    #[test]
    fn pin_the_library_and_credit_its_sources() {
        let guide = include_str!("../../../docs/forest-pack.md");
        assert!(guide.contains(PIN));
        assert_eq!(
            credits()
                .unwrap()
                .matches("https://polyhaven.com/a/")
                .count(),
            27
        );
        let files = launches();
        assert_eq!(files.len(), 5);
        for body in files.values() {
            assert!(body.contains("cd /d \"%~dp0\"") && body.contains(&ENTRY.join(" ")));
            assert!(body.contains(".\\taktvale-3d.exe") && body.contains(PACK));
            assert!(!body.replace("\r\n", "").contains('\n'));
        }
        assert_eq!(
            serde_json::from_str::<Value>(SETTINGS).unwrap(),
            json!({"version":1,"fps":60})
        );
        for (name, _, mode) in SHORTCUTS {
            assert!(files[&format!("{name}.cmd")].contains(&format!("--display {DISPLAY} {mode}")));
        }
        let shot = &files["Shoot.cmd"];
        assert!(!shot.contains(DISPLAY));
        assert!(shot.contains("album=Album-%RANDOM%-%RANDOM%"));
        assert!(shot.contains("creek check \"%album%\""));
    }
}
