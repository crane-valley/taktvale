#[path = "host/src/sources.rs"]
mod walk;

use std::{io, path::Path};
pub use walk::Sources;

const INPUTS: [&str; 25] = [
    "action/Cargo.lock",
    "action/Cargo.toml",
    "action/build.rs",
    "action/compare.schema.json",
    "action/content",
    "action/expedition/Cargo.toml",
    "action/expedition/build.rs",
    "action/expedition/content",
    "action/expedition/src",
    "action/host/Cargo.toml",
    "action/host/src",
    "action/replay/Cargo.toml",
    "action/replay/src",
    "action/scenario.schema.json",
    "action/settlement/Cargo.toml",
    "action/settlement/build.rs",
    "action/settlement/content",
    "action/settlement/src",
    "action/sources.rs",
    "action/space/Cargo.toml",
    "action/space/content",
    "action/space/src",
    "action/src",
    "physics/compound/Cargo.toml",
    "physics/compound/src",
];

pub fn find(repo: &Path) -> io::Result<Sources> {
    walk::find(repo, &INPUTS, &[])
}

pub fn digest(repo: &Path, files: &[String]) -> io::Result<String> {
    let hash = walk::digest(repo, files)?;
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}
