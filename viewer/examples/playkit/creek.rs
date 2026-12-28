//! Assemble only the known forest library and its offline Windows player.
use super::*;
use payload::client;

const PACK: &str = "fir-creek.tvf";
const SITE: &str = "fir-creek.tvfc";
#[derive(Clone, Copy)]
pub(super) struct Library {
    bytes: u64,
    digest: &'static str,
}

const LIBRARIES: [Library; 4] = [
    Library {
        bytes: 540_542_528,
        digest: "b359a80a04db5ecd42e587828d23e5ec1d4af96bf3c4ca985ccfbbad5b9a3860",
    },
    Library {
        bytes: 442_818_532,
        digest: "e98ce2fc349c256037174533014d5570525a6108cc5a25fc3d5b945e25040ea0",
    },
    Library {
        bytes: 540_555_209,
        digest: "84fe527d696fc59b6918bf3c76496af1a6737ecbc15512d54363ac7194145097",
    },
    Library {
        bytes: 442_820_734,
        digest: "f61929250e95cb7426228ae8b83d625c517dcf115577f3c5444ae19df9babb3f",
    },
];
const SCENE: &str = "scene.json";
const EFFECTS: &str = "fire.json";
const DISPLAY: &str = "display.json";
const SETTINGS: &str = "{\n  \"version\": 1,\n  \"fps\": 60\n}\n";
const ENTRY: [&str; 5] = ["--effects", EFFECTS, "creek", "--scene", SCENE];
const NATIVE_ENTRY: [&str; 7] = [
    "--effects",
    EFFECTS,
    "creek",
    "--backend",
    "native",
    "--scene",
    SCENE,
];
const SHORTCUTS: [(&str, &str, &str); 4] = [
    ("Start", "", "play"),
    ("Tour", "", "tour"),
    ("Night", "--light night ", "tour"),
    ("Lean", "--quality lean ", "play"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Backend {
    Reference,
    Native,
    Cooked,
}

impl Backend {
    pub(super) fn native(self) -> bool {
        matches!(self, Self::Native | Self::Cooked)
    }
    pub(super) fn flag(flag: &std::ffi::OsStr) -> Option<Self> {
        match flag.to_str()? {
            "--fir-creek" => Some(Self::Reference),
            "--fir-creek-native" => Some(Self::Native),
            "--fir-creek-cooked" => Some(Self::Cooked),
            _ => None,
        }
    }

    pub(super) fn feature(self) -> &'static str {
        match self {
            Self::Reference => "fir-creek",
            Self::Native | Self::Cooked => "fir-creek,native-forest",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Reference => "fir-creek",
            Self::Native => "fir-creek-native",
            Self::Cooked => "fir-creek-cooked",
        }
    }

    fn guide(self) -> &'static str {
        match self {
            Self::Reference => include_str!("FIR-CREEK.md"),
            Self::Native => include_str!("FIR-CREEK-NATIVE.md"),
            Self::Cooked => include_str!("FIR-CREEK-COOKED.md"),
        }
    }
}

pub(super) fn check_source(path: &Path) -> Result<Library> {
    let info = fs::symlink_metadata(path)?;
    ensure!(info.is_file(), "Expected a regular Fir Creek pack");
    let pin = LIBRARIES
        .into_iter()
        .find(|file| file.bytes == info.len())
        .context("Unexpected Fir Creek pack size")?;
    ensure!(
        hash(path)? == pin.digest,
        "Expected the pinned CC0 Fir Creek pack"
    );
    Ok(pin)
}

fn launches(backend: Backend, record: &Value) -> Result<BTreeMap<String, String>> {
    let entry = match backend {
        Backend::Reference => ENTRY.join(" "),
        Backend::Native => NATIVE_ENTRY.join(" "),
        Backend::Cooked => format!(
            "creek --backend native --cooked {SITE} {}",
            site_pin(record)?
        ),
    };
    let mut files = BTreeMap::new();
    for (label, extra, mode) in SHORTCUTS {
        let action = format!("{extra}{entry} --display {DISPLAY} {mode} {PACK}");
        files.insert(
            format!("{label}.cmd"),
            payload::launcher("", &action, false, true),
        );
    }
    if backend.native() {
        for (name, quality, history) in [
            ("Preview.cmd", "lean", ""),
            ("Full Preview.cmd", "full", ""),
            ("Temporal Preview.cmd", "lean", "--temporal wind "),
        ] {
            let preview =
                format!("--quality {quality} {entry} --size hd --fps 30 {history}play {PACK}");
            files.insert(name.into(), payload::launcher("", &preview, false, true));
        }
        let action = format!("{entry} --display {DISPLAY} --temporal wind play {PACK}");
        files.insert(
            "Temporal.cmd".into(),
            payload::launcher("", &action, false, true),
        );
    }
    let shoot = |height| {
        format!(
            concat!(
                "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n",
                "set \"RANDOM=\"\r\nset \"album=Album-%RANDOM%-%RANDOM%\"\r\n",
                ".\\taktvale-3d.exe {} --size {} album {} \"%album%\"\r\n",
                "if errorlevel 1 (pause & exit /b 1)\r\n",
                ".\\taktvale-3d.exe creek check \"%album%\"\r\n",
                "if errorlevel 1 (pause & exit /b 1)\r\n",
                "echo Open %album%\\REPORT.md to view the photographs.\r\npause\r\n"
            ),
            entry, height, PACK
        )
    };
    files.insert("Shoot.cmd".into(), shoot(1080));
    if backend.native() {
        files.insert("Shoot-4K.cmd".into(), shoot(2160));
    }
    Ok(files)
}

fn credits() -> Result<String> {
    let (_, list) = include_str!("../../../docs/forest-pack.md")
        .split_once("## Credits and terms")
        .context("Missing forest credits")?;
    Ok(format!("# Fir Creek art{list}"))
}

fn manifest(backend: Backend, pin: Library) -> Value {
    let mut record = json!({"format":1,"pack":PACK,"bytes":pin.bytes,"sha256":pin.digest,"scene":SCENE,"effects":EFFECTS,"display":DISPLAY});
    if backend.native() {
        record["backend"] = json!("native");
        record["graphics_api"] = json!("D3D12");
    }
    record
}

fn site_pin(record: &Value) -> Result<&str> {
    let hash = record["product"]["manifest_blake3_256"]
        .as_str()
        .context("Missing cooked site hash")?;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid cooked site hash"
    );
    Ok(hash)
}

fn cook(stage: &Path, pack: &Path) -> Result<Value> {
    let source = "authoring.tvf";
    fs::copy(pack, stage.join(source))?;
    let pin = check_source(&stage.join(source))?;
    let convert = |args: &[&str]| -> Result<Value> {
        Ok(serde_json::from_slice(&run(client(stage, "taktvale-3d")
            .arg("creek")
            .args(args))?)?)
    };
    let directory = convert(&["reindex", source, PACK])?;
    let product = convert(&["cook", PACK, SITE])?;
    ensure!(
        directory["format"] == "TVFIR003"
            && product["format"] == "TVFC0001"
            && product["directory_sha256"] == directory["pack"],
        "Mismatched site and directory"
    );
    fs::remove_file(stage.join(source))?;
    Ok(
        json!({"format":2,"backend":"native","graphics_api":"D3D12","pack":PACK,"site":SITE,
        "source_sha256":pin.digest,"bytes":fs::metadata(stage.join(PACK))?.len(),"sha256":hash(&stage.join(PACK))?,
        "display":DISPLAY,"product":product,"directory":directory}),
    )
}

pub(super) fn install(root: &Path, stage: &Path, pack: &Path, backend: Backend) -> Result<Value> {
    let record = if backend == Backend::Cooked {
        cook(stage, pack)?
    } else {
        let path = stage.join(PACK);
        fs::copy(pack, &path)?;
        let pin = check_source(&path)?;
        fs::copy(root.join("viewer/scenes/fir-creek.json"), stage.join(SCENE))?;
        fs::copy(
            root.join("viewer/effects/fir-creek.json"),
            stage.join(EFFECTS),
        )?;
        manifest(backend, pin)
    };
    fs::write(stage.join(DISPLAY), SETTINGS)?;
    fs::write(stage.join("START-HERE.md"), backend.guide())?;
    fs::write(stage.join("ART.md"), credits()?)?;
    fs::write(stage.join("CC0-1.0.txt"), include_str!("CC0-1.0.txt"))?;
    for (name, body) in launches(backend, &record)? {
        fs::write(stage.join(name), body)?;
    }
    Ok(record)
}

pub(super) fn exercise(dir: &Path, out: &Path, backend: Backend) -> Result<()> {
    let query = |prefix: &[&str], args: &[&str]| -> Result<Value> {
        Ok(serde_json::from_slice(&run(client(dir, "taktvale-3d")
            .args(prefix)
            .args(args))?)?)
    };
    let baked = backend == Backend::Cooked;
    let kit: Value = if baked {
        serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?
    } else {
        Value::Null
    };
    let record = &kit["fir_creek"];
    let pin = if baked { site_pin(record)? } else { "" };
    let local = |args: &[&str]| {
        if baked {
            query(&["creek", "--cooked", SITE, pin], args)
        } else {
            query(&ENTRY, args)
        }
    };
    for (name, body) in launches(backend, record)? {
        ensure!(
            fs::read_to_string(dir.join(name))? == body,
            "Unexpected launcher"
        );
    }
    ensure!(
        fs::read_to_string(dir.join(DISPLAY))? == SETTINGS,
        "Unexpected presentation settings"
    );
    let expected = if baked {
        ensure!(
            !dir.join(SCENE).try_exists()?
                && !dir.join(EFFECTS).try_exists()?
                && !dir.join("authoring.tvf").try_exists()?
                && record["sha256"] == hash(&dir.join(PACK))?,
            "Unexpected cooked kit contents"
        );
        record["bytes"]
            .as_u64()
            .context("Missing cooked pack size")?
    } else {
        check_source(&dir.join(PACK))?.bytes
    };
    let verified = local(&["validate", PACK])?;
    let inspected = local(&["inspect", PACK])?;
    let default = query(&["creek"], &["validate"])?;
    let walk = &inspected["walk"];
    ensure!(
        verified["scene"] == default
            && inspected["scene"] == default
            && verified["pack"]["pack"] == inspected["directory_sha256"]
            && verified["pack"]["bytes"] == expected
            && verified["placements"] == inspected["instances"]
            && walk["overlapping_ticks"] == 0
            && default["cameras"].as_array().is_some_and(|v| v.len() == 12),
        "Unexpected forest or obstructed walk"
    );
    if baked {
        ensure!(
            inspected["directory_sha256"] == record["directory"]["pack"],
            "Wrong cooked pack"
        );
        for quality in ["full", "lean"] {
            let result = query(
                &["--quality", quality, "creek"],
                &["compare-load", PACK, PACK, SITE, pin, "1"],
            )?;
            ensure!(
                result["quality"] == quality && result["instances"] == inspected["instances"],
                "Cooked layout differs"
            );
        }
        return Ok(());
    }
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
            &["--fir-creek-native"],
            &["--fir-creek-native", "missing"],
            &["--fir-creek-native", "", "kit"],
            &["--fir-creek-native", "file", "--mesh"],
            &["--studio", "--fir-creek-native", "a", "b"],
            &["--mesh", "--fir-creek-native", "a", "b"],
            &["--fir-creek-native", "--mesh", "a", "b"],
        ] {
            assert!(parse(parts).is_err());
        }
        let (dest, mode) = parse(&["--fir-creek", "my pack.tvf", "my kit"]).unwrap();
        assert_eq!(dest, Path::new("my kit"));
        assert!(
            matches!(mode, Product::Forest(p, Backend::Reference) if p == Path::new("my pack.tvf"))
        );
        let (dest, mode) = parse(&["--fir-creek-native", "my pack.tvf", "my native kit"]).unwrap();
        assert_eq!(dest, Path::new("my native kit"));
        assert!(
            matches!(mode, Product::Forest(p, Backend::Native) if p == Path::new("my pack.tvf"))
        );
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
        let mut sizes = std::collections::BTreeSet::new();
        for pin in LIBRARIES {
            assert!(sizes.insert(pin.bytes));
            assert!(guide.contains(pin.digest));
            let manifest = manifest(Backend::Native, pin);
            assert_eq!(manifest["bytes"], pin.bytes);
            assert_eq!(manifest["sha256"], pin.digest);
        }
        assert_eq!(
            credits()
                .unwrap()
                .matches("https://polyhaven.com/a/")
                .count(),
            27
        );
        let files = launches(Backend::Reference, &Value::Null).unwrap();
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

    #[test]
    fn cooked_launches_pin_the_static_product() {
        let pin = "bc".repeat(32);
        let record = json!({"product":{"manifest_blake3_256":pin}});
        let map = launches(Backend::Cooked, &record).unwrap();
        let editable = launches(Backend::Native, &Value::Null).unwrap();
        assert_eq!(map.len(), editable.len());
        for (name, body) in map {
            assert_eq!(
                body,
                editable[&name].replace(
                    &NATIVE_ENTRY.join(" "),
                    &format!("creek --backend native --cooked {SITE} {pin}")
                )
            );
            assert!(!body.contains(SCENE) && !body.contains(EFFECTS));
        }
        for id in [
            String::new(),
            "x".repeat(64),
            "&".repeat(64),
            "a".repeat(65),
        ] {
            assert!(
                launches(
                    Backend::Cooked,
                    &json!({"product":{"manifest_blake3_256":id}})
                )
                .is_err()
            );
        }
        assert!(matches!(
            Backend::flag(std::ffi::OsStr::new("--fir-creek-cooked")),
            Some(Backend::Cooked)
        ));
    }

    #[test]
    fn native_selects_d3d12_for_every_graphical_launcher_and_records_it() {
        let native = launches(Backend::Native, &Value::Null).unwrap();
        let reference = launches(Backend::Reference, &Value::Null).unwrap();
        assert_eq!(native.len(), 10);
        assert_eq!(
            native["Full Preview.cmd"],
            native["Preview.cmd"].replace("--quality lean", "--quality full")
        );
        assert_eq!(
            native["Preview.cmd"],
            native["Lean.cmd"].replace("--display display.json", "--size hd --fps 30")
        );
        assert!(!native["Preview.cmd"].contains(DISPLAY));
        assert_eq!(
            native["Temporal Preview.cmd"],
            native["Preview.cmd"].replace(" play ", " --temporal wind play ")
        );
        assert_eq!(
            native["Shoot-4K.cmd"],
            native["Shoot.cmd"].replace("--size 1080", "--size 2160")
        );
        assert_eq!(
            native["Temporal.cmd"],
            native["Start.cmd"].replace(" play ", " --temporal wind play ")
        );
        for (name, original) in reference {
            assert_eq!(
                native[&name],
                original.replacen("creek --scene", "creek --backend native --scene", 1)
            );
        }
        let shot = &native["Shoot.cmd"];
        assert!(shot.contains("creek check \"%album%\""));
        assert!(shot.contains("--size 1080 album "));
        assert!(!shot.contains(DISPLAY));
        assert!(native.values().all(|body| !body.contains("--dxc")));
        let native_manifest = manifest(Backend::Native, LIBRARIES[1]);
        let reference_manifest = manifest(Backend::Reference, LIBRARIES[0]);
        assert_eq!(native_manifest["backend"], "native");
        assert_eq!(native_manifest["graphics_api"], "D3D12");
        assert!(reference_manifest.get("backend").is_none());
        for key in ["pack", "scene", "effects", "display"] {
            assert_eq!(native_manifest[key], reference_manifest[key]);
        }
        assert_eq!(Backend::Native.feature(), "fir-creek,native-forest");
        assert_eq!(Backend::Native.label(), "fir-creek-native");
        assert!(Backend::Native.guide().contains("creek --backend native"));
    }
}
