use super::{capture::Capture, *};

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

fn recipe(metadata: &Value) -> Result<&'static str> {
    for (key, id) in [
        ("online_server", "kit:online-server"),
        ("online", "kit:online"),
        ("alder_reach", "kit:alder-reach"),
    ] {
        if !metadata[key].is_null() {
            return Ok(id);
        }
    }
    bail!("Unknown kit")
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
    let installed = format!("{}{}", build.product, env::consts::EXE_SUFFIX);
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
                            == Some(&source(
                                "viewer/alder-reach/examples/playkit/ONLINE-SERVER.md"
                            )?)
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
                ensure!(
                    actual.get("START-HERE.md")
                        == Some(&source("viewer/alder-reach/examples/playkit/ONLINE.md")?),
                    "Stale online room guide"
                );
                for bin in [
                    "taktvale-online",
                    "taktvale-camp",
                    "taktvale-alder",
                    "taktvale-emberford",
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
                    matches!(leaf.as_str(), "room.json" | "key.pk8" | "role")
                }),
                "Invitation material in a play kit"
            );
        }
        if !build.sdk.is_empty() {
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
        json!({"manifest":name,"recipe":if playkit {recipe(&metadata)?} else {"archive:action"},
            "checked_sources":sources,"verified_binary":installed,"files":actual}),
    )
}
