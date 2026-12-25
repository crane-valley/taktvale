//! Prepare and exercise a native kit from a trusted source tree and local Cargo cache.
mod alder;
mod bellback;
mod creek;
mod crossing;
#[path = "../../../action/package/data.rs"]
mod data;
mod expedition;
mod field;
mod notices;
mod online;
mod passage;
mod payload;
mod ridgewater;
mod road;
mod workshop;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const TARGET: &str = if cfg!(windows) {
    "x86_64-pc-windows-msvc"
} else {
    "x86_64-unknown-linux-gnu"
};
const FLAGS: &str = if cfg!(windows) {
    "-Ctarget-cpu=x86-64 -Ctarget-feature=+crt-static"
} else {
    "-Ctarget-cpu=x86-64"
};
const PROGRAMS: [(&str, &[&str]); 2] = [
    ("action", &["taktvale", "taktvale-party", "taktvale-camp"]),
    ("viewer", &["taktvale-3d", "taktvale-art"]),
];
const USAGE: &str = "Expected [--studio] [--mesh [--heron OBJ]] NEW_DIRECTORY or --fir-creek PACK NEW_DIRECTORY or --fir-creek-native PACK NEW_DIRECTORY or --fir-creek-cooked PACK NEW_DIRECTORY or --online NEW_DIRECTORY or --online-server NEW_DIRECTORY or --alder-reach NEW_DIRECTORY or --copper-wake NEW_DIRECTORY or --passage BRIEF PIER OUTLINE --scene SCENE NEW_DIRECTORY or --settlement BRIEF --cameras CAMERAS NEW_DIRECTORY or --timber-crossing NEW_DIRECTORY or --ridgewater NEW_DIRECTORY or --bellback NEW_DIRECTORY or --bellback-cooked NEW_DIRECTORY or --bellback-workshop NEW_DIRECTORY or --beacon-road NEW_DIRECTORY or --campaign PROJECT_JSON --scene SCENE_JSON NEW_DIRECTORY or --expedition mission|brief|save|campaign INPUT --scene SCENE_JSON NEW_DIRECTORY or --expedition cooked|book PRODUCT ID --scene SCENE_JSON NEW_DIRECTORY";

fn run(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = cmd
        .output()
        .with_context(|| format!("Cannot run {:?}", cmd.get_program()))?;
    ensure!(
        result.status.success(),
        "{:?} failed with {}: {}",
        cmd.get_program(),
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result.stdout)
}

fn hash(path: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

fn inventory(root: &Path) -> Result<BTreeMap<String, String>> {
    fn scan(base: &Path, path: &Path, files: &mut BTreeMap<String, String>) -> Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    entry.metadata()?.file_attributes() & 0x400 == 0,
                    "Unexpected reparse point"
                );
            }
            if kind.is_dir() {
                scan(base, &path, files)?;
            } else {
                ensure!(kind.is_file(), "Unexpected link or special file");
                let relative = path
                    .strip_prefix(base)?
                    .to_str()
                    .context("Invalid filename")?
                    .replace('\\', "/");
                ensure!(
                    files.insert(relative, hash(&path)?).is_none(),
                    "Duplicate filename"
                );
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    scan(root, root, &mut files)?;
    Ok(files)
}

fn binary(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn programs(
    root: &Path,
    stage: &Path,
    studio: bool,
    woodland: Option<creek::Backend>,
    product: &Product,
) -> Result<Value> {
    let rustc = String::from_utf8(run(Command::new("rustc").arg("-Vv"))?)?;
    ensure!(
        rustc.lines().any(|l| l == format!("host: {TARGET}"))
            && rustc
                .lines()
                .any(|l| l == "commit-hash: d453bdd8f092d099bc336f0bda4163f809ad18e0")
            && cfg!(any(target_os = "windows", target_os = "linux")),
        "Use the pinned native x64 toolchain on Windows or Linux"
    );
    let mut packages = Vec::new();
    let creek = [("viewer", &["taktvale-3d"][..])];
    let native_creek = [("viewer/fir-creek", &["taktvale-fir-creek"][..])];
    let field_camera = [("viewer/ridgewater", &["taktvale-ridgewater"][..])];
    let village = [
        ("viewer/alder-reach", &["taktvale-alder"][..]),
        ("action", &["taktvale-camp"][..]),
    ];
    let timber = [("viewer/timber-crossing", &["taktvale-crossing"][..])];
    let bellback = [("viewer/bellback", &["taktvale-bellback"][..])];
    let trip = [
        bellback[0],
        ("formats/expedition", &["taktvale-expedition"][..]),
    ];
    let server = [("action", &["taktvale-online"][..])];
    let online = [
        bellback[0],
        village[0],
        ("action", &["taktvale-camp", "taktvale-online"][..]),
    ];
    let voyage = [trip[0], trip[1], village[0], village[1]];
    let road = [bellback[0], ("action", &["taktvale-party"][..])];
    let workshop = [bellback[0], ("tools/strikes", &["taktvale-strike"][..])];
    let tools = match woodland {
        Some(creek::Backend::Native | creek::Backend::Cooked) => &native_creek[..],
        Some(creek::Backend::Reference) => &creek[..],
        None if matches!(product, Product::OnlineServer) => &server[..],
        None if matches!(product, Product::Online) => &online[..],
        None if matches!(product, Product::Ridgewater) => &field_camera[..],
        None if matches!(product, Product::Passage(_)) => &voyage[..],
        None if matches!(product, Product::Alder(_)) => &village[..],
        None if matches!(product, Product::Crossing) => &timber[..],
        None if matches!(
            product,
            Product::Expedition(_) | Product::Book(_) | Product::CookedBellback
        ) =>
        {
            &trip[..]
        }
        None if matches!(product, Product::Road(_)) => &road[..],
        None if matches!(product, Product::Workshop) => &workshop[..],
        None if matches!(product, Product::Bellback) => &bellback[..],
        None => &PROGRAMS[..],
    };
    for &(folder, names) in tools {
        let mut cargo = Command::new(env!("CARGO"));
        let features = if let Some(backend) = woodland {
            Some(["--features", backend.feature()])
        } else if folder == "action" && matches!(product, Product::Online | Product::OnlineServer) {
            Some(["--features", "online-play"])
        } else {
            (studio && folder == "viewer").then_some(["--features", "studio-ui"])
        };
        let targets: &[&str] = if woodland.is_some_and(creek::Backend::native) {
            &["--bin", "taktvale-fir-creek"]
        } else if woodland.is_some() {
            &["--bin", "taktvale-3d"]
        } else if matches!(product, Product::OnlineServer) {
            &["--bin", "taktvale-online"]
        } else if folder == "action" && matches!(product, Product::Online) {
            &["--bin", "taktvale-online", "--bin", "taktvale-camp"]
        } else if folder == "action" && matches!(product, Product::Road(_)) {
            &["--bin", "taktvale-party"]
        } else if folder == "action" && matches!(product, Product::Alder(_) | Product::Passage(_)) {
            &["--bin", "taktvale-camp"]
        } else {
            &["--bins"]
        };
        let status = cargo
            .current_dir(root.join(folder))
            .args([
                "build",
                "--frozen",
                "--release",
                "--no-default-features",
                "--target",
                TARGET,
            ])
            .args(targets)
            .args(features.into_iter().flatten())
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env("RUSTFLAGS", FLAGS)
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()?;
        ensure!(status.success(), "Could not build {folder}");
        let meta: Value = serde_json::from_slice(&run(Command::new(env!("CARGO"))
            .current_dir(root.join(folder))
            .args([
                "metadata",
                "--frozen",
                "--no-default-features",
                "--format-version",
                "1",
                "--filter-platform",
                TARGET,
            ])
            .args(features.into_iter().flatten()))?)?;
        let crates = meta["packages"]
            .as_array()
            .context("Missing package metadata")?;
        if folder == "action" && matches!(product, Product::Online | Product::OnlineServer) {
            online::server::check_packages(crates)?;
        }
        let release = Path::new(
            meta["target_directory"]
                .as_str()
                .context("Missing target directory")?,
        )
        .join(TARGET)
        .join("release");
        for name in names {
            let installed = if woodland.is_some_and(creek::Backend::native) {
                "taktvale-3d"
            } else {
                name
            };
            data::executable(
                fs::File::open(release.join(binary(name)))?,
                stage.join(binary(installed)),
            )
            .with_context(|| format!("Copy {name}"))?;
        }
        packages.extend_from_slice(crates);
    }
    let licenses = notices::install(root, stage, &packages, product)?;
    Ok(
        json!({"format":1,"target":TARGET,"rustc":rustc,"rustflags":FLAGS,"packages":licenses,"studio_ui":studio}),
    )
}

fn tar() -> Result<Command> {
    #[cfg(windows)]
    return Ok(Command::new(
        PathBuf::from(env::var_os("SystemRoot").context("Missing Windows root")?)
            .join("System32/tar.exe"),
    ));
    #[cfg(not(windows))]
    Ok(Command::new("tar"))
}

enum Assets {
    Compact,
    Streamed,
    Heron(PathBuf),
}

fn options(args: &[std::ffi::OsString]) -> Result<(&Path, Assets, bool)> {
    let (studio, args) = match args {
        [flag, rest @ ..] if flag == "--studio" => (true, rest),
        _ => (false, args),
    };
    let (dir, assets) = match args {
        [dir] => (dir, Assets::Compact),
        [flag, dir] if flag == "--mesh" => (dir, Assets::Streamed),
        [flag, key, file, dir] if flag == "--mesh" && key == "--heron" => {
            (dir, Assets::Heron(PathBuf::from(file)))
        }
        _ => bail!("{USAGE}"),
    };
    ensure!(
        !dir.is_empty() && !dir.to_string_lossy().starts_with("--"),
        "Provide a new directory"
    );
    Ok((Path::new(dir), assets, studio))
}

enum Product {
    Online,
    OnlineServer,
    Bellback,
    CookedBellback,
    Road(Option<road::Source>),
    Expedition(expedition::Source),
    Book(road::binary::Source),
    Passage(Option<passage::Source>),
    Workshop,
    Crossing,
    Alder(Option<alder::Source>),
    Ridgewater,
    Valley(Assets, bool),
    Forest(PathBuf, creek::Backend),
}

impl Product {
    fn native(&self) -> bool {
        matches!(
            self,
            Self::Online
                | Self::OnlineServer
                | Self::Bellback
                | Self::CookedBellback
                | Self::Road(_)
                | Self::Expedition(_)
                | Self::Book(_)
                | Self::Passage(_)
                | Self::Workshop
                | Self::Alder(_)
                | Self::Crossing
                | Self::Ridgewater
                | Self::Forest(_, creek::Backend::Native | creek::Backend::Cooked)
        )
    }
}

fn request(args: &[std::ffi::OsString]) -> Result<(&Path, Product)> {
    if let [flag, dir] = args
        && flag == "--copper-wake"
    {
        ensure!(
            !dir.is_empty() && !dir.to_string_lossy().starts_with("--"),
            "{USAGE}"
        );
        return Ok((Path::new(dir), Product::Passage(None)));
    }
    if let [flag, brief, pier, route, key, scene, dir] = args
        && flag == "--passage"
        && key == "--scene"
    {
        ensure!(
            ![brief, pier, route, scene, dir]
                .iter()
                .any(|s| s.is_empty() || s.to_string_lossy().starts_with("--")),
            "{USAGE}"
        );
        return Ok((
            Path::new(dir),
            Product::Passage(Some(passage::Source::new(
                brief.into(),
                pier,
                route.into(),
                scene.into(),
            )?)),
        ));
    }
    if let [flag, kind, input, id @ .., scene_flag, scene, dir] = args
        && flag == "--expedition"
        && scene_flag == "--scene"
    {
        ensure!(
            ![input, scene, dir]
                .iter()
                .any(|s| s.is_empty() || s.to_string_lossy().starts_with("--")),
            "{USAGE}"
        );
        if kind == "book" || kind == "campaign" {
            let book = road::binary::Source::new(kind, input.into(), id, scene.into())?;
            return Ok((Path::new(dir), Product::Book(book)));
        }
        let source = expedition::Source::new(kind, input.into(), id, scene.into())?;
        return Ok((Path::new(dir), Product::Expedition(source)));
    }
    if let [flag, brief, key, cameras, dir] = args
        && flag == "--settlement"
        && key == "--cameras"
    {
        ensure!(
            ![brief, cameras, dir]
                .iter()
                .any(|s| s.is_empty() || s.to_string_lossy().starts_with("--")),
            "{USAGE}"
        );
        return Ok((
            Path::new(dir),
            Product::Alder(Some(alder::Source {
                brief: brief.into(),
                cameras: cameras.into(),
            })),
        ));
    }
    if let [flag, project, scene_flag, scene, dir] = args
        && flag == "--campaign"
        && scene_flag == "--scene"
    {
        ensure!(
            ![project, scene, dir]
                .iter()
                .any(|s| s.is_empty() || s.to_string_lossy().starts_with("--")),
            "{USAGE}"
        );
        return Ok((
            Path::new(dir),
            Product::Road(Some(road::Source {
                project: project.into(),
                scene: scene.into(),
            })),
        ));
    }
    if let [flag, dir] = args
        && (flag == "--online"
            || flag == "--online-server"
            || flag == "--alder-reach"
            || flag == "--timber-crossing"
            || flag == "--ridgewater"
            || flag == "--beacon-road"
            || flag == "--bellback"
            || flag == "--bellback-cooked"
            || flag == "--bellback-workshop")
    {
        ensure!(
            !dir.is_empty() && !dir.to_string_lossy().starts_with("--"),
            "Provide a new directory"
        );
        return Ok((
            Path::new(dir),
            if flag == "--online" {
                Product::Online
            } else if flag == "--online-server" {
                Product::OnlineServer
            } else if flag == "--alder-reach" {
                Product::Alder(None)
            } else if flag == "--beacon-road" {
                Product::Road(None)
            } else if flag == "--bellback" {
                Product::Bellback
            } else if flag == "--bellback-cooked" {
                Product::CookedBellback
            } else if flag == "--bellback-workshop" {
                Product::Workshop
            } else if flag == "--ridgewater" {
                Product::Ridgewater
            } else {
                Product::Crossing
            },
        ));
    }
    if let [flag, pack, dir] = args
        && let Some(backend) = creek::Backend::flag(flag)
    {
        ensure!(
            !pack.is_empty()
                && !dir.is_empty()
                && ![pack, dir]
                    .iter()
                    .any(|s| s.to_string_lossy().starts_with("--")),
            "Expected {} PACK NEW_DIRECTORY",
            flag.to_string_lossy()
        );
        return Ok((Path::new(dir), Product::Forest(pack.into(), backend)));
    }
    let (dir, assets, studio) = options(args)?;
    Ok((dir, Product::Valley(assets, studio)))
}

fn package(out: &Path, product: Product) -> Result<Value> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = match env!("CARGO_PKG_NAME") {
        "taktvale-viewer" => manifest.parent(),
        "taktvale-ridgewater"
        | "taktvale-fir-creek"
        | "taktvale-alder"
        | "taktvale-crossing"
        | "taktvale-bellback" => manifest.parent().and_then(Path::parent),
        _ => None,
    }
    .context("Missing project root")?;
    let (mesh, studio, woodland) = match &product {
        Product::OnlineServer => (false, false, None),
        Product::Online if cfg!(target_os = "linux") => (false, false, None),
        Product::Online
        | Product::Ridgewater
        | Product::Alder(_)
        | Product::Crossing
        | Product::Bellback
        | Product::CookedBellback
        | Product::Workshop
        | Product::Expedition(_)
        | Product::Book(_)
        | Product::Passage(_)
        | Product::Road(_) => {
            ensure!(cfg!(windows), "Build the stage kit on Windows x64");
            ensure!(
                env::var_os("TAKTVALE_DXC").is_some_and(|path| !path.is_empty()),
                "Set TAKTVALE_DXC to the installed Windows SDK x64 dxc.exe"
            );
            (false, false, None)
        }
        Product::Valley(assets, studio) => (!matches!(assets, Assets::Compact), *studio, None),
        Product::Forest(pack, backend) => {
            ensure!(cfg!(windows), "Build the Fir Creek kit on Windows x64");
            if backend.native() {
                ensure!(
                    env::var_os("TAKTVALE_DXC").is_some_and(|path| !path.is_empty()),
                    "Set TAKTVALE_DXC to the installed Windows SDK x64 dxc.exe"
                );
            }
            creek::check_source(pack)?;
            (false, false, Some(*backend))
        }
    };
    let stage = out.join("Taktvale");
    fs::create_dir(out).context("Provide a new, private output directory")?;
    fs::create_dir(&stage)?;
    let mut manifest = programs(root, &stage, studio, woodland, &product)?;
    let fonts = manifest["packages"]
        .as_object()
        .context("Missing package list")?
        .keys()
        .any(|id| id.starts_with("ab_glyph-"));
    ensure!(fonts == studio, "Unexpected editor dependency selection");
    let native = product.native();
    let server = matches!(product, Product::OnlineServer);
    let room = matches!(product, Product::Online);
    let workshop = matches!(product, Product::Workshop);
    let bellback = workshop || matches!(product, Product::Bellback);
    let cooked_bellback = matches!(product, Product::CookedBellback);
    let settlement = matches!(product, Product::Alder(_));
    let crossing = matches!(product, Product::Crossing);
    let camera = matches!(product, Product::Ridgewater);
    let road = matches!(product, Product::Road(_));
    let authored = matches!(product, Product::Road(Some(_)));
    let trip = matches!(product, Product::Expedition(_));
    let book = matches!(product, Product::Book(_));
    let voyage = matches!(product, Product::Passage(_));
    match product {
        Product::OnlineServer => manifest["online_server"] = online::server::install(&stage)?,
        Product::Online => manifest["online"] = online::install(root, &stage)?,
        Product::CookedBellback => {
            manifest["bellback"] = bellback::cooked::install(root, &stage, out)?;
        }
        Product::Bellback | Product::Workshop => {
            manifest["bellback"] = bellback::install(root, &stage)?;
            if workshop {
                manifest["workshop"] = workshop::install(root, &stage, out)?;
            }
        }
        Product::Passage(source) => {
            manifest["passage"] = passage::install(root, &stage, out, source)?
        }
        Product::Book(source) => manifest["campaign_book"] = source.install(root, &stage)?,
        Product::Expedition(source) => manifest["expedition"] = source.install(root, &stage)?,
        Product::Road(None) => manifest["beacon_road"] = road::install(root, &stage)?,
        Product::Road(Some(source)) => manifest["campaign"] = source.install(root, &stage)?,
        Product::Ridgewater => manifest["ridgewater"] = ridgewater::install(root, &stage)?,
        Product::Alder(source) => manifest["alder_reach"] = alder::install(root, &stage, source)?,
        Product::Crossing => manifest["timber_crossing"] = crossing::install(root, &stage)?,
        Product::Valley(assets, _) => {
            manifest["mesh"] = payload::install(root, &stage, assets, studio)?
        }
        Product::Forest(pack, backend) => {
            manifest["fir_creek"] = creek::install(root, &stage, &pack, backend)?
        }
    }
    let files = inventory(&stage)?;
    if native {
        ensure!(
            !files.keys().any(|name| {
                let basename = name.rsplit('/').next().unwrap_or(name);
                ["dxc.exe", "dxcompiler.dll", "dxil.dll"]
                    .iter()
                    .any(|file| basename.eq_ignore_ascii_case(file))
            }),
            "The native kit must not contain SDK DXC files"
        );
    }
    manifest["files"] = json!(files);
    fs::write(
        stage.join("kit.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    let mut expected: BTreeMap<String, String> = serde_json::from_value(manifest["files"].clone())?;
    expected.insert("kit.json".to_owned(), hash(&stage.join("kit.json"))?);
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let label = if server {
        "online-server"
    } else if room {
        "online"
    } else if voyage {
        "passage"
    } else if book {
        "campaign-book"
    } else if trip {
        "expedition"
    } else if authored {
        "campaign"
    } else if road {
        "beacon-road"
    } else if workshop {
        "bellback-workshop"
    } else if cooked_bellback {
        "bellback-cooked"
    } else if bellback {
        "bellback"
    } else if settlement {
        "alder-reach"
    } else if crossing {
        "timber-crossing"
    } else if camera {
        "ridgewater"
    } else {
        woodland.map_or("play", creek::Backend::label)
    };
    let name = format!("taktvale-{label}-{TARGET}.{ext}");
    let archive = out.join(&name);
    let mut cmd = tar()?;
    cmd.current_dir(out);
    if cfg!(windows) {
        cmd.args(["-a", "-cf"]);
    } else {
        cmd.arg("-czf");
    }
    run(cmd.arg(&name).arg("Taktvale"))?;
    let extracted = out.join("install test");
    fs::create_dir(&extracted)?;
    run(tar()?.current_dir(&extracted).arg("-xf").arg(&archive))?;
    let installed = extracted.join("Taktvale");
    ensure!(
        inventory(&installed)? == expected,
        "Archive did not preserve the staged files"
    );
    if server {
        online::server::exercise(&installed, out)?;
    } else if room {
        online::exercise(&installed, out)?;
    } else if voyage {
        passage::exercise(&installed, out)?;
    } else if book {
        road::binary::exercise(&installed, out)?;
    } else if trip {
        expedition::exercise(&installed, out)?;
    } else if road {
        road::exercise(&installed, out, authored)?;
    } else if cooked_bellback {
        bellback::cooked::exercise(&installed)?;
    } else if bellback {
        bellback::exercise(&installed, out)?;
        if workshop {
            workshop::exercise(&installed, out)?;
        }
    } else if settlement {
        alder::exercise(&installed, out)?;
    } else if crossing {
        crossing::exercise(&installed, out)?;
    } else if camera {
        ridgewater::exercise(&installed, out)?;
    } else if let Some(backend) = woodland {
        creek::exercise(&installed, out, backend)?;
    } else {
        payload::exercise(&installed, out, mesh, studio)?;
    }
    ensure!(
        inventory(&installed)? == expected,
        "Probe modified the installation"
    );
    let digest = hash(&archive)?;
    let dist = out.join("dist");
    fs::create_dir(&dist)?;
    fs::rename(&archive, dist.join(&name))?;
    fs::write(
        dist.join(format!("{name}.sha256")),
        format!("{digest}  {name}\n"),
    )?;
    Ok(
        json!({"format":1,"target":TARGET,"sha256":digest,"archive":name,"files":expected.len(),"mesh":mesh,
        "crates":manifest["packages"].as_object().unwrap().len(),"installed_checks":true,"studio_ui":studio}),
    )
}

fn main() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if matches!(args.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        println!(
            "For --online on Windows, --fir-creek-native, --fir-creek-cooked, --beacon-road, --campaign, --expedition, --bellback, --bellback-cooked, --bellback-workshop, --ridgewater, --alder-reach, --copper-wake, --passage, --settlement or --timber-crossing, set TAKTVALE_DXC to the installed Windows SDK x64 dxc.exe."
        );
        return Ok(());
    }
    let (dir, product) = request(&args)?;
    let out = std::path::absolute(dir)?;
    println!("{}", package(&out, product)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn online_is_an_explicit_native_product() {
        let args = ["--online".into(), "new kit".into()];
        let (path, product) = request(&args).unwrap();
        assert_eq!(path, Path::new("new kit"));
        assert!(matches!(product, Product::Online) && product.native());
        assert!(request(&["--online".into(), "--studio".into()]).is_err());
        let (_, server) = request(&["--online-server".into(), "server".into()]).unwrap();
        assert!(matches!(server, Product::OnlineServer) && server.native());
        assert!(request(&["--online-server".into(), "--studio".into()]).is_err());
    }

    #[test]
    fn sculpture_requires_streamed_scenery_and_separate_output() {
        let args = |parts: &[&str]| {
            parts
                .iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>()
        };
        for bad in [
            &["--mesh"][..],
            &["--studio"],
            &["--studio", "--mesh"],
            &["--studio", "--studio", "out"],
            &["--heron", "in.obj", "out"],
            &["--mesh", "--heron"],
            &["--mesh", "--heron", "in.obj"],
        ] {
            assert!(options(&args(bad)).is_err());
        }
        let files = args(&["--mesh", "--heron", "the sculpture.obj", "new kit"]);
        let (out, assets, studio) = options(&files).unwrap();
        assert!(!studio);
        assert_eq!(out, Path::new("new kit"));
        assert!(matches!(assets,Assets::Heron(f) if f==Path::new("the sculpture.obj")));
        let files = args(&["--studio", "--mesh", "--heron", "in.obj", "kit"]);
        let (_, assets, studio) = options(&files).unwrap();
        assert!(studio && matches!(assets, Assets::Heron(_)));
        for mode in [
            vec!["kit"],
            vec!["--mesh", "kit"],
            vec!["--studio", "kit"],
            vec!["--studio", "--mesh", "kit"],
        ] {
            let args = args(&mode);
            let (_, assets, studio) = options(&args).unwrap();
            assert_eq!(studio, mode.contains(&"--studio"));
            assert_eq!(matches!(assets, Assets::Streamed), mode.contains(&"--mesh"));
        }
    }
    #[test]
    fn built_in_files_have_distinct_paths() {
        let mut set = std::collections::BTreeSet::new();
        for (_, bins) in PROGRAMS {
            for name in bins {
                assert!(set.insert(binary(name)));
            }
        }
        assert_eq!(set.len(), 5);
    }
}
