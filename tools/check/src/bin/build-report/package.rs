//! Check an extracted, pristine archive. Never run the installed programs.
use super::{capture::Capture, *};
mod cooked;

fn scan(base: &Path, dir: &Path, files: &mut Files) -> Result<()> {
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        if regular(&path)?.is_dir() {
            scan(base, &path, files)?;
        } else {
            let name = portable(path.strip_prefix(base)?)?;
            ensure!(
                files.insert(name, hash(&path)?).is_none(),
                "Duplicate installed file"
            );
        }
    }
    Ok(())
}

fn forest(root: &Path, dir: &Path, entry: &Value, files: &Files) -> Result<()> {
    let guide = fs::read_to_string(root.join("docs/forest-pack.md"))?;
    let (_, credits) = guide
        .split_once("## Credits and terms")
        .context("Missing credits")?;
    ensure!(
        files.get("ART.md") == Some(&digest(format!("# Fir Creek art{credits}").as_bytes())),
        "Stale forest credits"
    );
    let pack = files.get("fir-creek.tvf").context("Missing forest pack")?;
    ensure!(
        entry["pack"] == "fir-creek.tvf"
            && entry["sha256"] == *pack
            && entry["bytes"] == fs::metadata(dir.join("fir-creek.tvf"))?.len(),
        "Incorrect forest pack"
    );
    match entry["format"].as_u64() {
        Some(1) => {
            for (staged, source) in [("scene.json", "scenes"), ("fire.json", "effects")] {
                ensure!(
                    files.get(staged)
                        == Some(&hash(
                            &root.join(format!("viewer/{source}/fir-creek.json"))
                        )?),
                    "Stale forest {staged}"
                );
            }
            ensure!(
                !files.contains_key("fir-creek.tvfc"),
                "Unexpected cooked site"
            );
        }
        Some(2) => ensure!(
            entry["site"] == "fir-creek.tvfc"
                && files.contains_key("fir-creek.tvfc")
                && entry["product"]["format"] == "TVFC0001"
                && entry["directory"]["format"] == "TVFIR003"
                && entry["directory"]["bytes"] == entry["bytes"]
                && entry["directory"]["pack"].is_string()
                && entry["directory"]["pack"] == entry["product"]["directory_sha256"]
                && entry["product"]["bytes"] == fs::metadata(dir.join("fir-creek.tvfc"))?.len()
                && !["scene.json", "fire.json", "authoring.tvf"]
                    .iter()
                    .any(|name| files.contains_key(*name)),
            "Incorrect cooked kit contents"
        ),
        _ => bail!("Unrecognized forest kit"),
    }
    Ok(())
}

// The standalone archive predates kit.json. Rebuild its expected license
// inventory from the resolved target packages and this compiler's sysroot.
fn licenses(root: &Path, target: &str) -> Result<Files> {
    let metadata: Value =
        serde_json::from_slice(&output(cargo().current_dir(root.join("action")).args([
            "metadata",
            "--format-version",
            "1",
            "--frozen",
            "--filter-platform",
            target,
        ]))?)?;
    let mut files = Files::new();
    for pkg in metadata["packages"]
        .as_array()
        .context("Missing action packages")?
    {
        if pkg["source"].is_null() {
            continue;
        }
        let name = pkg["name"].as_str().context("Missing dependency name")?;
        let version = pkg["version"]
            .as_str()
            .context("Missing dependency version")?;
        let dir = Path::new(
            pkg["manifest_path"]
                .as_str()
                .context("Missing dependency manifest")?,
        )
        .parent()
        .context("Missing dependency root")?;
        let names: &[&str] = match name {
            "generic-array" => &["LICENSE"],
            "unicode-ident" => &["LICENSE-MIT", "LICENSE-UNICODE"],
            _ => &["LICENSE-MIT"],
        };
        for file in names {
            let path = format!("licenses/{name}-{version}/{file}");
            ensure!(
                files.insert(path, hash(&dir.join(file))?).is_none(),
                "Overlapping license paths"
            );
        }
    }
    let compiler = String::from_utf8(output(Command::new("rustc").args(["--print", "sysroot"]))?)?;
    let rust = Path::new(compiler.trim()).join("share/doc/rust");
    files.insert(
        "licenses/COPYRIGHT-library.html".into(),
        hash(&rust.join("COPYRIGHT-library.html"))?,
    );
    for entry in fs::read_dir(rust.join("licenses"))? {
        let path = entry?.path();
        files.insert(
            format!("licenses/{}", portable(path.strip_prefix(&rust)?)?),
            hash(&path)?,
        );
    }
    Ok(files)
}

fn recipe(metadata: &Value) -> &'static str {
    for (key, id) in [
        ("online_server", "kit:online-server"),
        ("online", "kit:online"),
        ("ridgewater", "kit:ridgewater"),
        ("fir_creek", "kit:fir-creek"),
        ("bellback", "kit:bellback"),
        ("alder_reach", "kit:alder-reach"),
        ("timber_crossing", "kit:timber-crossing"),
        ("passage", "kit:passage"),
        ("campaign_book", "kit:expedition"),
        ("expedition", "kit:expedition"),
        ("beacon_road", "kit:expedition"),
        ("campaign", "kit:expedition"),
    ] {
        if !metadata[key].is_null() {
            return id;
        }
    }
    "kit:viewer"
}

pub fn verify(root: &Path, dir: &Path, build: &Capture) -> Result<Value> {
    ensure!(regular(dir)?.is_dir(), "Expected an extracted kit");
    let mut actual = Files::new();
    scan(dir, dir, &mut actual)?;
    let playkit = actual.contains_key("kit.json");
    let name = if playkit { "kit.json" } else { "build.json" };
    let metadata: Value = serde_json::from_slice(&read(&dir.join(name))?)?;
    ensure!(
        metadata["target"] == build.target && metadata["rustflags"] == build.flags,
        "Wrong target or compiler flags"
    );
    let program = if build.product == "taktvale-fir-creek" {
        "taktvale-3d"
    } else {
        &build.product
    };
    let installed = format!("{program}{}", env::consts::EXE_SUFFIX);
    ensure!(
        actual.get(&installed) == Some(&build.binary),
        "Installed program differs from the captured binary: {installed}"
    );
    let mut sources = Files::new();
    let mut source = |name: &str| -> Result<String> {
        let id = hash(&file(root, name)?)?;
        sources.insert(name.to_owned(), id.clone());
        Ok(id)
    };
    for notice in ["LICENSE", "NOTICE"] {
        ensure!(
            actual.get(notice) == Some(&source(notice)?),
            "Stale {notice}"
        );
    }
    if playkit {
        ensure!(
            metadata["format"] == 1
                && metadata["rustc"]
                    .as_str()
                    .is_some_and(|s| s.trim() == build.compiler),
            "Wrong kit format or toolchain"
        );
        ensure!(
            actual.get("THIRD_PARTY_NOTICES.md") == Some(&source("THIRD_PARTY_NOTICES.md")?),
            "Stale third-party notices"
        );
        let mut expected: Files = serde_json::from_value(metadata["files"].clone())?;
        ensure!(
            expected.insert(name.into(), actual[name].clone()).is_none() && expected == actual,
            "Kit inventory differs from installed files"
        );
        let online = &metadata["online"];
        let server = &metadata["online_server"];
        if build.product == "taktvale-online"
            || actual.contains_key(&format!("taktvale-online{}", env::consts::EXE_SUFFIX))
            || !online.is_null()
            || !server.is_null()
        {
            let dedicated = !server.is_null();
            let room = if dedicated {
                server
            } else {
                &online["capabilities"]
            };
            ensure!(
                room["event"] == "capabilities"
                    && room["wire"] == 1
                    && room["routes"] == json!(["direct", "relay"])
                    && room["games"] == json!(["emberford", "alder", "race"])
                    && room["source"]
                        == build
                            .action
                            .as_ref()
                            .context("Missing room identity")?
                            .source,
                "Stale online room capabilities"
            );
            if dedicated {
                let entry = format!("taktvale-online{}", env::consts::EXE_SUFFIX);
                ensure!(
                    online.is_null()
                        && build.product == "taktvale-online"
                        && actual.get("START-HERE.md")
                            == Some(&source("viewer/examples/playkit/ONLINE-SERVER.md")?)
                        && actual.keys().all(|file| file == &entry
                            || file.starts_with("licenses/")
                            || matches!(
                                file.as_str(),
                                "LICENSE"
                                    | "NOTICE"
                                    | "THIRD_PARTY_NOTICES.md"
                                    | "kit.json"
                                    | "START-HERE.md"
                            )),
                    "Unexpected dedicated room installation"
                );
            } else {
                let scene = source("viewer/bellback/examples/trail.json")?;
                ensure!(
                    online["scene"] == scene
                        && actual.get("trail.json") == Some(&scene)
                        && actual.get("START-HERE.md")
                            == Some(&source("viewer/examples/playkit/ONLINE.md")?),
                    "Stale online room, scene or guide"
                );
                for bin in [
                    "taktvale-online",
                    "taktvale-camp",
                    "taktvale-alder",
                    "taktvale-bellback",
                ] {
                    let exe = format!("{bin}{}", env::consts::EXE_SUFFIX);
                    ensure!(
                        actual.contains_key(&exe),
                        "Missing online play kit component {exe}"
                    );
                }
                ensure!(
                    actual.contains_key("Start.cmd") == cfg!(windows),
                    "Unexpected room launcher selection"
                );
            }
            ensure!(
                !actual.keys().any(|name| {
                    let leaf = name.rsplit('/').next().unwrap().to_ascii_lowercase();
                    matches!(
                        leaf.as_str(),
                        "room.json" | "key.pk8" | "departure.json" | "role"
                    )
                }),
                "Invitation material in a play kit"
            );
        }
        if !metadata["fir_creek"].is_null() {
            source("docs/forest-pack.md")?;
            if metadata["fir_creek"]["format"] == 1 {
                source("viewer/scenes/fir-creek.json")?;
                source("viewer/effects/fir-creek.json")?;
            } else {
                cooked::site(dir, &metadata["fir_creek"])?;
            }
            forest(root, dir, &metadata["fir_creek"], &actual)?;
        }
        if !metadata["passage"].is_null() {
            ensure!(
                actual.get("README.md") == Some(&source("docs/passage-kit.md")?),
                "Stale passage guide"
            );
            cooked::passage(dir, &metadata["passage"])?;
            if metadata["passage"]["quay_examples"] == true {
                for (path, input) in [
                    ("Source/settlement.json", "action/examples/copper-quay.json"),
                    ("Source/route.json", "action/examples/copper-wake.json"),
                    ("Source/scene.json", "viewer/bellback/examples/trail.json"),
                    ("Source/quay.json", "viewer/cameras/quay.json"),
                    ("Source/quay-lodge.json", "action/examples/quay-lodge.json"),
                    ("Source/quay-fires.json", "action/examples/quay-fires.json"),
                    ("Source/kiln-tide.json", "action/examples/kiln-tide.json"),
                    (
                        "Source/kiln-scene.json",
                        "viewer/bellback/examples/kiln-tide.json",
                    ),
                    (
                        "Source/kiln-sight.json",
                        "viewer/bellback/examples/kiln-sight.json",
                    ),
                ] {
                    ensure!(
                        actual.get(path) == Some(&source(input)?),
                        "Stale passage input {path}"
                    );
                }
            }
        }
        cooked::views(root, dir, &metadata, &mut source)?;
        if build.product == "taktvale-ridgewater" {
            for (staged, name) in [
                ("ridgewater.json", "action/examples/ridgewater.json"),
                (
                    "river-bank.json",
                    "viewer/ridgewater/examples/river-bank.json",
                ),
                (
                    "field-trip.json",
                    "viewer/ridgewater/examples/field-trip.json",
                ),
                (
                    "three-moments.json",
                    "viewer/ridgewater/examples/three-moments.json",
                ),
                ("START-HERE.md", "viewer/examples/playkit/RIDGEWATER.md"),
            ] {
                ensure!(
                    actual.get(staged) == Some(&source(name)?),
                    "Stale kit input {staged}"
                );
            }
        }
        if !build.shaders.is_empty() {
            ensure!(
                !actual.keys().any(|path| matches!(
                    path.rsplit('/')
                        .next()
                        .unwrap()
                        .to_ascii_lowercase()
                        .as_str(),
                    "dxc.exe" | "dxil.dll" | "dxcompiler.dll"
                )),
                "SDK files in player kit"
            );
        }
    } else {
        ensure!(
            build.product == "taktvale"
                && metadata["profile"] == "release"
                && metadata["binary_sha256"] == build.binary
                && metadata["compiler"] == build.compiler.lines().next().unwrap()
                && metadata["source"]
                    == build
                        .action
                        .as_ref()
                        .context("Missing source identity")?
                        .source,
            "Wrong action package provenance"
        );
        ensure!(
            actual.get("README.txt") == Some(&source("action/package/README.txt")?),
            "Stale action package guide"
        );
        let mut expected = licenses(root, &build.target)?;
        for name in [
            "build.json",
            "README.txt",
            "LICENSE",
            "NOTICE",
            installed.as_str(),
        ] {
            expected.insert(name.into(), actual[name].clone());
        }
        ensure!(
            actual == expected,
            "Unexpected archive inventory or license"
        );
    }
    Ok(
        json!({"manifest":name,"recipe":if playkit {recipe(&metadata)} else {"archive:action"},
            "checked_sources":sources,"verified_binary":installed,"files":actual}),
    )
}
