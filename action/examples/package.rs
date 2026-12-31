#[path = "../package/data.rs"]
mod data;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TRACE: &[u8] = include_bytes!("../tests/crossfire.trace.json");
const TARGET: &str = env!("ACTION_TARGET");
const LOCAL: [&str; 7] = [
    "taktvale-action",
    "taktvale-compound",
    "taktvale-expedition",
    "taktvale-host",
    "taktvale-replay",
    "taktvale-settlement",
    "taktvale-space",
];
const EXE: &str = if cfg!(windows) {
    "taktvale.exe"
} else {
    "taktvale"
};

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn run(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = cmd.output()?;
    if !result.status.success() {
        return Err(format!(
            "{} failed ({}): {}",
            cmd.get_program().to_string_lossy(),
            result.status,
            String::from_utf8_lossy(&result.stderr)
        )
        .into());
    }
    Ok(result.stdout)
}

fn cargo() -> Command {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.current_dir(env!("CARGO_MANIFEST_DIR"));
    cmd
}

fn tar() -> Command {
    #[cfg(windows)]
    return Command::new(
        Path::new(&env::var_os("SystemRoot").expect("Windows root")).join("System32/tar.exe"),
    );
    #[cfg(not(windows))]
    Command::new("tar")
}

fn build(stage: &Path) -> Result<()> {
    let rust = String::from_utf8(run(Command::new("rustc").args(["-Vv"]))?)?;
    if !rust.lines().any(|line| line == format!("host: {TARGET}"))
        || !rust
            .lines()
            .any(|line| line == "commit-hash: d453bdd8f092d099bc336f0bda4163f809ad18e0")
        || !matches!(
            TARGET,
            "x86_64-pc-windows-msvc" | "x86_64-unknown-linux-gnu"
        )
    {
        return Err("Use the pinned native x64 compiler".into());
    }
    let flags = if cfg!(windows) {
        "-Ctarget-cpu=x86-64 -Ctarget-feature=+crt-static"
    } else {
        "-Ctarget-cpu=x86-64"
    };
    let status = cargo()
        .args([
            "build",
            "--locked",
            "--release",
            "--target",
            TARGET,
            "--bin",
            "taktvale",
        ])
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("RUSTFLAGS", flags)
        .status()?;
    if !status.success() {
        return Err("Release build failed".into());
    }
    let metadata: Value = serde_json::from_slice(&run(cargo().args([
        "metadata",
        "--locked",
        "--offline",
        "--format-version",
        "1",
        "--filter-platform",
        TARGET,
    ]))?)?;
    let binary = Path::new(
        metadata["target_directory"]
            .as_str()
            .ok_or("Missing target directory")?,
    )
    .join(TARGET)
    .join("release")
    .join(EXE);
    data::executable(fs::File::open(binary)?, stage.join(EXE))?;
    let manifest = json!({
        "package": env!("CARGO_PKG_NAME"),
        "version": env!("CARGO_PKG_VERSION"),
        "target": TARGET, "profile": "release", "rustflags": flags,
        "compiler": rust.lines().next(), "source": env!("ACTION_SOURCE"),
        "binary_sha256": digest(&fs::read(stage.join(EXE))?),
    });
    fs::write(
        stage.join("build.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    let action = Path::new(env!("CARGO_MANIFEST_DIR"));
    for name in ["LICENSE", "NOTICE"] {
        data::copy(action.join("..").join(name), stage.join(name))?;
    }
    data::copy(action.join("package/README.txt"), stage.join("README.txt"))?;
    licenses(stage, &metadata)
}

fn licenses(stage: &Path, metadata: &Value) -> Result<()> {
    let licenses = stage.join("licenses");
    fs::create_dir(&licenses)?;
    for package in metadata["packages"].as_array().ok_or("Missing packages")? {
        if package["source"].is_null() {
            let known = package["name"]
                .as_str()
                .is_some_and(|name| LOCAL.contains(&name));
            if !known || package["license"] != "Apache-2.0" {
                return Err("Review new workspace dependencies".into());
            }
            continue;
        }
        let name = package["name"].as_str().ok_or("Missing crate name")?;
        let version = package["version"].as_str().ok_or("Missing crate version")?;
        let root = Path::new(
            package["manifest_path"]
                .as_str()
                .ok_or("Missing manifest")?,
        )
        .parent()
        .ok_or("Missing crate directory")?;
        let out = licenses.join(format!("{name}-{version}"));
        fs::create_dir(&out)?;
        match (name, package["license"].as_str()) {
            ("unicode-ident", Some("(MIT OR Apache-2.0) AND Unicode-3.0")) => (),
            (_, Some("MIT" | "MIT OR Apache-2.0" | "MIT/Apache-2.0" | "Unlicense OR MIT")) => (),
            _ => return Err(format!("Review license for {name} {version}").into()),
        }
        let mit = if name == "generic-array" {
            "LICENSE"
        } else {
            "LICENSE-MIT"
        };
        data::copy(root.join(mit), out.join(mit))?;
        if name == "unicode-ident" {
            data::copy(root.join("LICENSE-UNICODE"), out.join("LICENSE-UNICODE"))?;
        }
    }
    let sysroot = String::from_utf8(run(Command::new("rustc").args(["--print", "sysroot"]))?)?;
    let rust = Path::new(sysroot.trim()).join("share/doc/rust");
    data::copy(
        rust.join("COPYRIGHT-library.html"),
        licenses.join("COPYRIGHT-library.html"),
    )?;
    let texts = licenses.join("licenses");
    fs::create_dir(&texts)?;
    for entry in fs::read_dir(rust.join("licenses"))? {
        let file = entry?;
        data::copy(file.path(), texts.join(file.file_name()))?;
    }
    Ok(())
}

fn expected() -> Result<Vec<u8>> {
    let mut inspection: Value = serde_json::from_slice(TRACE)?;
    inspection["frames"] = json!([inspection["frames"][3]]);
    let mut bytes = TRACE.to_vec();
    serde_json::to_writer(&mut bytes, &inspection)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn check(actual: &[u8]) -> Result<()> {
    if actual != expected()? {
        return Err(format!(
            "Unexpected sample or inspection bytes ({} bytes, SHA-256 {})",
            actual.len(),
            digest(actual)
        )
        .into());
    }
    println!(
        "run={} inspect3={}",
        digest(TRACE),
        digest(&actual[TRACE.len()..])
    );
    Ok(())
}

fn native(archive: &Path, out: &Path) -> Result<()> {
    let install = out.join("fresh install");
    fs::create_dir(&install)?;
    run(tar().arg("-xf").arg(archive).arg("-C").arg(&install))?;
    let dir = install.join("taktvale");
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("build.json"))?)?;
    let exe = dir.join(EXE);
    if manifest["binary_sha256"] != digest(&fs::read(&exe)?) || manifest["target"] != TARGET {
        return Err("Installed manifest mismatch".into());
    }
    let mut bytes = Vec::new();
    for args in [&["run", "--sample"][..], &["inspect", "3", "--sample"]] {
        bytes.extend(run(Command::new(&exe)
            .current_dir(out)
            .env_clear()
            .args(args))?);
    }
    check(&bytes)
}

fn compile_probe(out: &Path) -> Result<PathBuf> {
    let probe = out.join(if cfg!(windows) {
        "install.exe"
    } else {
        "install"
    });
    let mut cmd = Command::new("rustc");
    cmd.args(["--edition=2024", "-Dwarnings", "-Ctarget-cpu=x86-64"]);
    if cfg!(windows) {
        cmd.arg("-Ctarget-feature=+crt-static");
    }
    run(cmd
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("package/install.rs"))
        .arg("-o")
        .arg(&probe))?;
    Ok(probe)
}

#[cfg(target_os = "linux")]
fn clean(archive: &Path, out: &Path, base: Option<PathBuf>) -> Result<()> {
    let base = base.ok_or("Pass the Ubuntu Base archive after --clean")?;
    if digest(&fs::read(&base)?)
        != "e77b6f10c2590cef872b33ee9f635a0e3fd1f57fb074c0e52b5c7f56147a0c86"
    {
        return Err("Unexpected Ubuntu Base image".into());
    }
    let root = out.join("ubuntu");
    fs::create_dir(&root)?;
    run(tar()
        .args(["--no-same-owner", "-xzf"])
        .arg(base)
        .arg("-C")
        .arg(&root))?;
    fs::copy(archive, root.join("sample.tar.gz"))?;
    fs::copy(compile_probe(out)?, root.join("install"))?;
    let bytes = run(Command::new("unshare")
        .args([
            "--user",
            "--map-current-user",
            "--net",
            "--mount",
            "--pid",
            "--fork",
            "--root",
        ])
        .arg(&root)
        .args([
            "--wd",
            "/",
            "/usr/bin/env",
            "-i",
            "PATH=/usr/bin:/bin",
            "/install",
            "/sample.tar.gz",
        ]))?;
    check(&bytes)?;
    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(any(windows, test))]
const SERVER_CORE: &str = include_str!("../package/servercore.txt");

#[cfg(any(windows, test))]
fn server_core_image(pin: &str) -> Result<&str> {
    let image = pin.trim();
    let digest = image.strip_prefix("mcr.microsoft.com/windows/servercore@sha256:");
    if !digest.is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) {
        return Err("Expected a pinned Windows Server Core image".into());
    }
    Ok(image)
}

#[cfg(windows)]
fn clean(archive: &Path, out: &Path, base: Option<PathBuf>) -> Result<()> {
    if base.is_some() {
        return Err("No image argument on Windows".into());
    }
    let probe = compile_probe(out)?;
    let image = server_core_image(SERVER_CORE)?;
    eprintln!("Pulling {image}");
    run(Command::new("docker").args(["pull", image]))?;
    eprintln!("Preparing Server Core filesystem");
    let created = run(Command::new("docker").args([
        "create",
        "--isolation=process",
        "--network=none",
        "--user",
        "ContainerUser",
        image,
        r"C:\install.exe",
        r"C:\sample.zip",
    ]))?;
    let id = std::str::from_utf8(&created)?.trim();
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Expected container ID".into());
    }
    let result = (|| -> Result<()> {
        for (path, name) in [(archive, "sample.zip"), (probe.as_path(), "install.exe")] {
            run(Command::new("docker")
                .arg("cp")
                .arg(path)
                .arg(format!("{id}:/{name}")))?;
        }
        eprintln!("Running the clean installation check");
        let bytes = run(Command::new("docker").args(["start", "--attach", id]))?;
        let code =
            run(Command::new("docker").args(["inspect", "--format", "{{.State.ExitCode}}", id]))?;
        if std::str::from_utf8(&code)?.trim() != "0" {
            return Err("Guest execution failed".into());
        }
        check(&bytes)
    })();
    run(Command::new("docker").args(["rm", id]))?;
    result
}

#[cfg(not(any(target_os = "linux", windows)))]
fn clean(_: &Path, _: &Path, _: Option<PathBuf>) -> Result<()> {
    Err("Unsupported target".into())
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let out = std::path::absolute(args.next().ok_or("Expected a new output directory")?)?;
    let mode = args.next();
    let base = args.next().map(PathBuf::from);
    if mode.as_deref().is_some_and(|flag| flag != "--clean") || args.next().is_some() {
        return Err("Expected OUTPUT [--clean [UBUNTU_BASE]]".into());
    }
    fs::create_dir(&out)?;
    let stage = out.join("taktvale");
    fs::create_dir(&stage)?;
    build(&stage)?;
    let suffix = if cfg!(windows) { "zip" } else { "tar.gz" };
    let name = format!(
        "taktvale-action-{}-{TARGET}.{suffix}",
        env!("CARGO_PKG_VERSION")
    );
    let archive = out.join(&name);
    run(tar().current_dir(&out).args(["-acf", &name, "taktvale"]))?;
    native(&archive, &out)?;
    if mode.is_some() {
        clean(&archive, &out, base)?;
        println!("Clean installation passed for {TARGET}");
    }
    let dist = out.join("dist");
    fs::create_dir(&dist)?;
    let line = format!("{}  {name}\n", digest(&fs::read(&archive)?));
    fs::rename(&archive, dist.join(&name))?;
    fs::write(dist.join(format!("{name}.sha256")), &line)?;
    print!("{line}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_a_server_core_digest() {
        let image = server_core_image(SERVER_CORE).unwrap();
        assert!(server_core_image("mcr.microsoft.com/windows/servercore:latest").is_err());
        assert!(server_core_image(&image[..image.len() - 1]).is_err());
        assert!(server_core_image(&image.replace("servercore", "other")).is_err());
        assert!(server_core_image(&format!("{image} extra")).is_err());
    }

    #[test]
    fn both_complete_outputs_are_required() -> Result<()> {
        let mut outputs = expected()?;
        check(&outputs)?;
        assert!(check(TRACE).is_err());
        outputs[TRACE.len()] ^= 1;
        assert!(check(&outputs).is_err());
        Ok(())
    }
}
