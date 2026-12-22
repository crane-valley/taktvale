//! SDK validation and offline shader builds for the Windows client.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::process::{Command, Output};

mod sdk;
pub use sdk::Dxc;
#[cfg(feature = "wgsl")]
mod wgsl;
#[cfg(feature = "wgsl")]
pub use wgsl::{build_forest, compile_file, compile_forest, forest_input_paths};
mod stage;
pub use stage::build_stage;

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn content_identity(bytes: &[u8]) -> Value {
    json!({ "algorithm": "BLAKE3-256", "digest": blake3::hash(bytes).to_hex().to_string() })
}

fn identity(name: &str, bytes: &[u8]) -> Value {
    json!({ "name": name, "bytes": bytes.len(), "sha256": sha256(bytes) })
}

fn derived(name: &str, bytes: &[u8]) -> Value {
    let mut result = identity(name, bytes);
    result["content_identity"] = content_identity(bytes);
    result
}

pub struct Artifacts {
    pub entries: Vec<String>,
    pub digest: String,
    pub bytecode_key: [u8; 32],
}

fn run_dxc(command: &mut Command) -> Result<Output> {
    let output = command.output().context("launch DXC")?;
    ensure!(
        output.status.success(),
        "DXC failed with {}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output)
}
