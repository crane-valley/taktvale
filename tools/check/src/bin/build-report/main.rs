//! Offline diagnostics for trusted checkouts. Reports never grant access or skip work.
mod capture;
mod graph;
mod isolate;
mod package;
mod region;
mod shaders;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Component, Path, PathBuf},
    process::Command,
};

type Files = BTreeMap<String, String>;
type Names = BTreeSet<String>;
const USAGE: &str = "\
build-report inventory ROOT [TRACKED_PATHS_NUL]
build-report dependencies ROOT
build-report inputs INVENTORY CONSUMER
build-report impact OLD_INVENTORY NEW_INVENTORY
build-report capture ROOT BIN [--release] [--region-tls|--online-play] [--kit DIRECTORY]
build-report isolate ROOT BIN [--release]
build-report audit INVENTORY CAPTURE
build-report proof INVENTORY COMBAT_DIRECTORY
build-report compare OLD_CAPTURE NEW_CAPTURE";

fn hash(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(
        &mut fs::File::open(path).with_context(|| format!("Open {}", path.display()))?,
        &mut hash,
    )?;
    Ok(format!("{:x}", hash.finalize()))
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 32 << 20;
    let file = fs::File::open(path).with_context(|| format!("Open {}", path.display()))?;
    let mut data = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(file, LIMIT + 1), &mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "Report or metadata too large");
    Ok(data)
}

fn output(command: &mut Command) -> Result<Vec<u8>> {
    let result = command
        .output()
        .with_context(|| format!("Run {:?}", command.get_program()))?;
    ensure!(
        result.status.success(),
        "{:?} failed: {}",
        command.get_program(),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result.stdout)
}

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn portable(path: &Path) -> Result<String> {
    Ok(path.to_str().context("Non-UTF-8 path")?.replace('\\', "/"))
}

fn relative(root: &Path, path: &Path) -> Result<String> {
    let full = path
        .canonicalize()
        .with_context(|| format!("Resolve {}", path.display()))?;
    portable(
        full.strip_prefix(root)
            .context("Input outside the source tree")?,
    )
}

fn regular(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Unexpected reparse point"
        );
    }
    ensure!(
        meta.is_dir() || meta.is_file(),
        "Unexpected link or special file"
    );
    Ok(meta)
}

fn file(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        !name.is_empty()
            && !name.contains(['\\', ':'])
            && name
                .split('/')
                .all(|p| !matches!(p, "" | "." | ".." | ".git"))
            && Path::new(name)
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "Invalid relative path {name:?}"
    );
    let path = root.join(name);
    ensure!(
        regular(&path)?.is_file() && relative(root, &path)? == name,
        "Not a regular input under the root: {name:?}"
    );
    Ok(path)
}

// The checksum detects accidental edits to a local record. It authenticates no producer.
fn wrap(kind: &str, data: impl Serialize) -> Result<Value> {
    let data = serde_json::to_value(data)?;
    Ok(
        json!({"format":1, "kind":kind, "advisory_only":true, "data":data,
        "sha256":digest(&serde_json::to_vec(&data)?) }),
    )
}

fn load<T: DeserializeOwned>(path: &str, kind: &str) -> Result<T> {
    let mut value: Value = serde_json::from_slice(&read(Path::new(path))?)?;
    ensure!(
        value["format"] == 1
            && value["kind"] == kind
            && value["advisory_only"] == true
            && value["sha256"] == digest(&serde_json::to_vec(&value["data"])?),
        "Incorrect or damaged {kind} report"
    );
    Ok(serde_json::from_value(value["data"].take())?)
}

fn run(args: &[String]) -> Result<Value> {
    match args {
        [op, root, rest @ ..] if op == "inventory" && rest.len() <= 1 => wrap(
            "inventory",
            graph::inventory(&Path::new(root).canonicalize()?, rest.first())?,
        ),
        [op, root] if op == "dependencies" => wrap(
            "dependencies",
            taktvale_check::locks::dependencies(&Path::new(root).canonicalize()?)?,
        ),
        [op, inventory, id] if op == "inputs" => graph::inputs(load(inventory, "inventory")?, id),
        [op, a, b] if op == "impact" => graph::impact(load(a, "inventory")?, load(b, "inventory")?),
        [op, root, bin, rest @ ..] if op == "capture" => wrap(
            "capture",
            capture::build(&Path::new(root).canonicalize()?, bin, rest)?,
        ),
        [op, root, bin, rest @ ..] if op == "isolate" => wrap(
            "capture",
            isolate::build(&Path::new(root).canonicalize()?, bin, rest)?,
        ),
        [op, inventory, capture] if op == "audit" => {
            graph::audit(load(inventory, "inventory")?, load(capture, "capture")?)
        }
        [op, inventory, directory] if op == "proof" => graph::proof(
            load(inventory, "inventory")?,
            &Path::new(directory).canonicalize()?,
        ),
        [op, a, b] if op == "compare" => region::compare(load(a, "capture")?, load(b, "capture")?),
        _ => bail!("{USAGE}"),
    }
}

fn main() -> Result<std::process::ExitCode> {
    use std::process::ExitCode;
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--help"] {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let value = run(&args)?;
    serde_json::to_writer(io::stdout().lock(), &value)?;
    println!();
    Ok(if value["ok"] == false {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
