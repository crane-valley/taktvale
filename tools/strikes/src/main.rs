//! Bake an evaluated blade marker and replay the expedition on the original inputs.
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
        [op, project, out, rest @ ..] if op == "bake" && rest.len() <= 1 => project::bake(
            Path::new(project),
            Path::new(out),
            rest.first().map(Path::new),
        ),
        _ => {
            bail!(
                "Use init|edge light|heavy NEW_PROJECT [SAVE] or bake PROJECT NEW_RESULT [SOURCE_DIR]"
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
