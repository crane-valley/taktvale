//! Prepare and exercise a native kit from a trusted source tree and local Cargo cache.
mod alder;
#[path = "../../../../action/package/data.rs"]
mod data;
mod notices;
mod online;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    io::{self, Read},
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
const USAGE: &str = "Expected --alder-reach NEW_DIRECTORY or --settlement BRIEF --cameras CAMERAS NEW_DIRECTORY or --online NEW_DIRECTORY or --online-server NEW_DIRECTORY";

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

fn client(dir: &Path, name: &str) -> Command {
    let mut cmd = Command::new(dir.join(binary(name)));
    cmd.current_dir(dir).stdin(Stdio::null());
    cmd
}

fn bounded(path: &Path, limit: u32) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular file");
    let mut data = Vec::new();
    file.take(u64::from(limit) + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= limit as usize, "File exceeds {limit} bytes");
    Ok(data)
}

enum Product {
    Online,
    OnlineServer,
    Alder(Option<alder::Source>),
}

impl Product {
    fn label(&self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::OnlineServer => "online-server",
            Self::Alder(_) => "alder-reach",
        }
    }

    fn programs(&self) -> &'static [(&'static str, &'static [&'static str])] {
        const PLAYER: (&str, &[&str]) = ("viewer/alder-reach", &["taktvale-alder"]);
        match self {
            Self::Online => &[PLAYER, ("action", &["taktvale-camp", "taktvale-online"])],
            Self::OnlineServer => &[("action", &["taktvale-online"])],
            Self::Alder(_) => &[PLAYER, ("action", &["taktvale-camp"])],
        }
    }
}

fn programs(root: &Path, stage: &Path, product: &Product) -> Result<Value> {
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
    for &(folder, names) in product.programs() {
        let mut cargo = Command::new(env!("CARGO"));
        let room = folder == "action" && !matches!(product, Product::Alder(_));
        let features = room.then_some(["--features", "online-play"]);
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
            .args(names.iter().flat_map(|name| ["--bin", name]))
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
        if room {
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
            data::executable(
                fs::File::open(release.join(binary(name)))?,
                stage.join(binary(name)),
            )
            .with_context(|| format!("Copy {name}"))?;
        }
        packages.extend_from_slice(crates);
    }
    let licenses = notices::install(root, stage, &packages)?;
    Ok(json!({"format":1,"target":TARGET,"rustc":rustc,"rustflags":FLAGS,"packages":licenses}))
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

fn request(args: &[OsString]) -> Result<(&Path, Product)> {
    let (paths, product) = match args {
        [flag, dir] if flag == "--online" => ([dir].to_vec(), Product::Online),
        [flag, dir] if flag == "--online-server" => ([dir].to_vec(), Product::OnlineServer),
        [flag, dir] if flag == "--alder-reach" => ([dir].to_vec(), Product::Alder(None)),
        [flag, brief, key, cameras, dir] if flag == "--settlement" && key == "--cameras" => (
            [dir, brief, cameras].to_vec(),
            Product::Alder(Some(alder::Source {
                brief: brief.into(),
                cameras: cameras.into(),
            })),
        ),
        _ => bail!("{USAGE}"),
    };
    ensure!(
        !paths
            .iter()
            .any(|s| s.is_empty() || s.to_string_lossy().starts_with("--")),
        "{USAGE}"
    );
    Ok((Path::new(paths[0]), product))
}

fn package(out: &Path, product: Product) -> Result<Value> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .context("Missing project root")?;
    let headless = match product {
        Product::OnlineServer => true,
        Product::Online => cfg!(target_os = "linux"),
        Product::Alder(_) => false,
    };
    if !headless {
        ensure!(cfg!(windows), "Build the player kit on Windows x64");
        ensure!(
            env::var_os("TAKTVALE_DXC").is_some_and(|path| !path.is_empty()),
            "Set TAKTVALE_DXC to the installed Windows SDK x64 dxc.exe"
        );
    }
    let stage = out.join("Taktvale");
    fs::create_dir(out).context("Provide a new, private output directory")?;
    fs::create_dir(&stage)?;
    let mut manifest = programs(root, &stage, &product)?;
    match &product {
        Product::OnlineServer => manifest["online_server"] = online::server::install(&stage)?,
        Product::Online => manifest["online"] = online::install(&stage)?,
        Product::Alder(source) => {
            manifest["alder_reach"] = alder::install(root, &stage, source.as_ref())?;
        }
    }
    let files = inventory(&stage)?;
    ensure!(
        !files.keys().any(|name| {
            let basename = name.rsplit('/').next().unwrap_or(name);
            ["dxc.exe", "dxcompiler.dll", "dxil.dll"]
                .iter()
                .any(|file| basename.eq_ignore_ascii_case(file))
        }),
        "The kit must not contain SDK DXC files"
    );
    manifest["files"] = json!(files);
    fs::write(
        stage.join("kit.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    let mut expected: BTreeMap<String, String> = serde_json::from_value(manifest["files"].clone())?;
    expected.insert("kit.json".to_owned(), hash(&stage.join("kit.json"))?);
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let name = format!("taktvale-{}-{TARGET}.{ext}", product.label());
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
    match product {
        Product::OnlineServer => online::server::exercise(&installed, out)?,
        Product::Online => online::exercise(&installed, out)?,
        Product::Alder(_) => alder::exercise(&installed, out)?,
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
        json!({"format":1,"target":TARGET,"sha256":digest,"archive":name,"files":expected.len(),
        "crates":manifest["packages"].as_object().unwrap().len(),"installed_checks":true}),
    )
}

fn main() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if matches!(args.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        println!(
            "For --alder-reach, --settlement or --online on Windows, set TAKTVALE_DXC to the installed Windows SDK x64 dxc.exe."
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
    fn each_product_takes_one_new_directory() {
        for (flag, label) in [
            ("--online", "online"),
            ("--online-server", "online-server"),
            ("--alder-reach", "alder-reach"),
        ] {
            let args = [flag.into(), "new kit".into()];
            let (path, product) = request(&args).unwrap();
            assert_eq!(path, Path::new("new kit"));
            assert_eq!(product.label(), label);
            assert!(request(&[flag.into(), "--extra".into()]).is_err());
            assert!(request(&[flag.into(), "".into()]).is_err());
            assert!(request(&args[..1]).is_err());
        }
        assert!(request(&["new kit".into()]).is_err());
    }
}
