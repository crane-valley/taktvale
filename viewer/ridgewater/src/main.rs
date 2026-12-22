//! Plan and photograph the views delivered to one wildlife observer.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use taktvale_action::wilds::{
    MAX_INPUT, Plan,
    network::record::{self, Recording},
};
use taktvale_bellback::{math, mesh};

mod camera;
#[path = "../../src/expedition/blade.rs"]
mod grove;
#[cfg(all(windows, target_arch = "x86_64"))]
mod photo;
mod terrain;

fn bytes(path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "File exceeds {limit} bytes");
    Ok(data)
}

fn create(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn run(args: &[String]) -> Result<Value> {
    if let [op, route, slot, start, stop, file] = args
        && op == "reference"
    {
        let plan = Plan::read(&bytes(route, MAX_INPUT)?).map_err(anyhow::Error::msg)?;
        let data = record::reference(plan, slot.parse()?, start.parse()?, stop.parse()?)?;
        let film = Recording::read(&data)?;
        create(Path::new(file), &data)?;
        return Ok(
            json!({"ok":true,"record":film.summary(),"bytes":data.len(),"sha256":digest(&data)}),
        );
    }
    let [op, path, rest @ ..] = args else {
        bail!(
            "Expected reference PLAN SLOT START STOP NEW_FILE, inspect FILE, verify FILE, scout FILE TICK, track FILE ID TICKS, check FILE SCRIPT or photo FILE SCRIPT NEW_DIRECTORY [--debug]"
        );
    };
    let data = bytes(path, record::MAX_BYTES)?;
    let film = Recording::read(&data)?;
    match (op.as_str(), rest) {
        ("inspect" | "verify", []) => {
            if op == "verify" {
                film.verify()?;
            }
            let ticks = film.views().iter().map(|v| v.tick()).collect::<Vec<_>>();
            Ok(
                json!({"ok":true,"record":film.summary(),"bytes":data.len(),"sha256":digest(&data),
                "verified_against_plan":op=="verify","ticks":ticks}),
            )
        }
        ("scout", [tick]) => camera::scout(&film, tick.parse()?),
        ("track", [id, ticks]) => Ok(serde_json::to_value(camera::track(
            &film,
            id.parse()?,
            ticks,
        )?)?),
        ("check", [script]) => {
            let shots = camera::Script::read(&film, &bytes(script, 16 * 1024)?)?;
            shots.inspect(&film)
        }
        ("photo", [script, dir, flags @ ..]) if flags.is_empty() || flags == ["--debug"] => {
            let script = camera::Script::read(&film, &bytes(script, 16 * 1024)?)?;
            photograph(&film, &data, &script, Path::new(dir), !flags.is_empty())
        }
        _ => bail!("Unknown operation or arguments"),
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
use photo::photograph;

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn photograph(_: &Recording, _: &[u8], _: &camera::Script, _: &Path, _: bool) -> Result<Value> {
    bail!("Photography requires Windows x64 and D3D12")
}

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match run(&args).context("Ridgewater camera") {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            println!("{}", json!({"ok":false,"error":format!("{e:#}")}));
            std::process::ExitCode::from(2)
        }
    }
}
