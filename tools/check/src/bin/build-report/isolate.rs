//! Rebuild a supported product with only its measured local inputs.
//! The trusted checkout supplies all sources. No external report selects files.
use super::*;

pub(super) fn supported(dir: &str) -> Result<()> {
    ensure!(
        matches!(dir, "action/settlement" | "action/expedition"),
        "Unsupported isolation target {dir}"
    );
    Ok(())
}

fn scratch(root: &Path, parent: &Path) -> Result<tempfile::TempDir> {
    // Use the canonical path for containment, but keep the ordinary absolute
    // spelling for Cargo. MSVC also gets this path in its response files.
    let parent = std::path::absolute(parent)?;
    let check = |path: &Path| -> Result<()> {
        ensure!(
            !path.canonicalize()?.starts_with(root),
            "Use a target directory outside the source tree for isolation"
        );
        Ok(())
    };
    if !parent.try_exists()? {
        ensure!(
            !parent.components().any(|part| part == Component::ParentDir),
            "Use an unambiguous path for a new target directory"
        );
        let mut existing = parent.as_path();
        while !existing.try_exists()? {
            existing = existing.parent().context("Missing target parent")?;
        }
        check(existing)?;
        fs::create_dir_all(&parent)?;
    }
    check(&parent)?;
    Ok(tempfile::Builder::new().prefix("i-").tempdir_in(parent)?)
}

pub fn build(root: &Path, bin: &str, options: &[String]) -> Result<capture::Capture> {
    let dir = capture::product(bin)?.0;
    supported(dir)?;
    ensure!(options.is_empty() || options == ["--release"], "{USAGE}");
    let parent = env::var_os("CARGO_TARGET_DIR").map_or_else(env::temp_dir, PathBuf::from);
    let temp = scratch(root, &parent)?;
    let baseline = capture::build(root, bin, options)?;
    let (missing, extra) = graph::boundary(&baseline, dir);
    ensure!(
        missing.is_empty() && extra.is_empty(),
        "Unexpected compiler inputs. Missing {missing:?}, forbidden {extra:?}"
    );

    let scratch = temp.path().canonicalize()?;
    let source = scratch.join("source");
    for (name, expected) in &baseline.inputs {
        let from = file(root, name)?;
        let to = source.join(name);
        fs::create_dir_all(to.parent().context("Missing source directory")?)?;
        fs::copy(from, &to)?;
        ensure!(&hash(&to)? == expected, "Input changed: {name}");
    }
    let mut isolated = capture::build_in(&source, bin, options, Some(&temp.path().join("b")))?;
    ensure!(
        isolated.inputs == baseline.inputs,
        "Isolation changed source inputs"
    );
    ensure!(
        isolated.packages == baseline.packages,
        "Isolation changed compilation units"
    );
    ensure!(isolated.sdk == baseline.sdk, "Isolation changed SDK inputs");
    ensure!(
        isolated.shaders.is_empty() && isolated.generated == baseline.generated,
        "Isolation changed generated data"
    );
    isolated.isolated_inputs = Some(baseline.inputs);
    temp.close()?;
    Ok(isolated)
}

#[test]
fn isolation_keeps_the_source_tree_out_of_ancestor_search() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let tree = root.join("checkout");
    let target = tree.join("target");
    fs::create_dir_all(&target)?;
    assert!(scratch(&tree, &target).is_err());
    assert!(scratch(&tree, &tree).is_err());
    let inside = target.join("new");
    assert!(scratch(&tree, &inside).is_err());
    assert!(!inside.exists());
    scratch(&tree, &root.join("new").join("target"))?.close()?;
    scratch(&tree, &root)?.close()?;
    Ok(())
}
