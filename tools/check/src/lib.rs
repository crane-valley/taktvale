//! Checks shared by the Linux proof runner and native build reports.
pub mod locks;

use anyhow::{Context, Result, ensure};
use std::path::Path;

/// Check before the launcher opens its Cargo group and again at the runner's write boundary.
pub fn workflow_paths(checkout: &Path, root: &Path, output: &Path) -> Result<()> {
    let project = checkout.canonicalize()?;
    let scratch = root
        .canonicalize()
        .with_context(|| format!("Resolve {}", root.display()))?;
    ensure!(
        !scratch.starts_with(&project),
        "Keep builds outside the checkout"
    );
    let output = std::path::absolute(output)?;
    let parent = output
        .parent()
        .context("Missing parent")?
        .canonicalize()
        .with_context(|| format!("Resolve parent of {}", output.display()))?;
    ensure!(
        !parent.starts_with(&project),
        "Keep evidence outside the checkout"
    );
    ensure!(!output.try_exists()?, "Expected a fresh output directory");
    Ok(())
}
