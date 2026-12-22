//! Bake an evaluated blade marker and replay the expedition on the original inputs.
mod aim;
mod edge;
mod path;
mod project;
mod replay;

use anyhow::{Result, bail};
use path::Attack;
use serde_json::{Value, json};
use std::{env, ffi::OsString, path::Path, process::ExitCode};

fn run(args: &[OsString]) -> Result<Value> {
    match args {
        [op, attack, out, rest @ ..] if (op == "init" || op == "edge") && rest.len() <= 1 => {
            let attack = match attack.to_str() {
                Some("light") => Attack::Light,
                Some("heavy") => Attack::Heavy,
                _ => bail!("Choose light or heavy"),
            };
            let save = project::recording(rest.first().map(Path::new))?;
            if op == "edge" {
                project::edge(attack, Path::new(out), save)
            } else {
                project::init(attack, Path::new(out), save, None)
            }
        }
        [op, boundary, slot, zone, out, rest @ ..] if op == "aim" && rest.len() <= 1 => {
            use taktvale_action::hunt::Zone;
            let boundary = boundary
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|t| *t != 0)
                .ok_or_else(|| anyhow::anyhow!("Use a positive boundary after a recorded input"))?;
            let slot = slot
                .to_str()
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|s| *s < 4)
                .ok_or_else(|| anyhow::anyhow!("Choose a slot from 0 to 3"))?;
            let zone = match zone.to_str() {
                Some("crown") => Zone::Crown,
                Some("shell") => Zone::Shell,
                _ => bail!("Choose crown or shell"),
            };
            let save = project::recording(rest.first().map(Path::new))?;
            project::aim(save, boundary - 1, slot, zone, Path::new(out))
        }
        [op, project, out, rest @ ..] if op == "bake" && rest.len() <= 1 => project::bake(
            Path::new(project),
            Path::new(out),
            rest.first().map(Path::new),
        ),
        _ => {
            bail!(
                "Use init|edge light|heavy NEW_PROJECT [SAVE], aim BOUNDARY SLOT crown|shell NEW_STUDY [SAVE] or bake PROJECT NEW_RESULT [SOURCE_DIR]"
            )
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let message: String = format!("{error:#}").chars().take(2048).collect();
            println!("{}", json!({"ok":false,"error":message}));
            ExitCode::FAILURE
        }
    }
}
