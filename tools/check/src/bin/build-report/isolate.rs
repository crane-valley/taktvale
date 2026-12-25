//! Rebuild a supported product with only its measured local inputs.
//! The trusted checkout supplies all sources. No external report selects files.
use super::*;

fn resolution_inputs(dir: &str) -> Result<&'static [&'static str]> {
    match dir {
        "action/settlement" | "action/expedition" => Ok(&[]),
        // Cargo resolves the packaging example and native-only dependencies
        // even if this particular target does not compile them.
        "viewer/ridgewater" => Ok(&[
            "action/Cargo.toml",
            "physics/compound/Cargo.toml",
            "rhi/d3d12/Cargo.toml",
            "rhi/windows/Cargo.toml",
            "tools/forest-shaders/Cargo.toml",
        ]),
        _ => bail!("Unsupported isolation target {dir}"),
    }
}

pub(super) fn inputs(dir: &str, compiled: &Files) -> Result<Names> {
    let mut inputs: Names = compiled.keys().cloned().collect();
    inputs.extend(resolution_inputs(dir)?.iter().map(|path| path.to_string()));
    Ok(inputs)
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
    resolution_inputs(dir)?;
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
    let mut staged = baseline.inputs.clone();
    for &path in resolution_inputs(dir)? {
        staged.insert(path.into(), hash(&file(root, path)?)?);
    }
    for (name, expected) in &staged {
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
        isolated.shaders == baseline.shaders && products(&isolated)? == products(&baseline)?,
        "Isolation changed generated data"
    );
    isolated.isolated_inputs = Some(staged);
    temp.close()?;
    Ok(isolated)
}

// Stage compilation publishes a fresh directory named with the process ID
// and time. Check every include against the verified manifest before
// comparing files by their stable names. Retain raw paths in the capture.
fn products(c: &capture::Capture) -> Result<Files> {
    use std::fmt::Write;

    let mut files = c.generated.clone();
    if c.shaders.is_empty() {
        return Ok(files);
    }
    ensure!(
        c.shaders.len() == 1 && c.shaders[0]["version"] == 1,
        "Expected stage shaders"
    );
    let dir = c
        .generated
        .keys()
        .find_map(|path| {
            path.strip_prefix("rhi/d3d12/")?
                .strip_suffix("/manifest.json")
        })
        .context("Missing stage directory")?;
    let (pid, time) = dir
        .strip_prefix("stage-dxil-")
        .and_then(|name| name.split_once('-'))
        .context("Unknown stage directory")?;
    pid.parse::<u32>()?;
    time.parse::<u128>()?;
    let mut include = String::new();
    let mut normalized = Files::new();
    for entry in c.shaders[0]["entries"]
        .as_array()
        .context("Missing stage entries")?
    {
        let name = entry["name"].as_str().context("Missing stage name")?;
        writeln!(
            include,
            "const {}:&[u8]=include_bytes!(\"{dir}/{name}.dxil\");",
            name.to_ascii_uppercase()
        )?;
    }
    writeln!(
        include,
        "pub const SHADER_MANIFEST:&str=include_str!(\"{dir}/manifest.json\");"
    )?;
    ensure!(
        files.remove("rhi/d3d12/stage_dxil.rs") == Some(digest(include.as_bytes())),
        "Stage includes differ from the verified entries"
    );
    let prefix = format!("rhi/d3d12/{dir}/");
    for (path, hash) in files {
        let name = path.strip_prefix(&prefix).unwrap_or(&path);
        ensure!(
            normalized.insert(name.into(), hash).is_none(),
            "Ambiguous product {name}"
        );
    }
    Ok(normalized)
}

#[test]
fn ridgewater_resolves_windows_on_linux_without_staging_its_source() -> Result<()> {
    let player = "viewer/ridgewater/src/main.rs";
    let manifest = "rhi/windows/Cargo.toml";
    let implementation = "rhi/windows/src/lib.rs";
    let mut compiled = Files::from([(player.into(), digest(b"main"))]);
    let linux = inputs("viewer/ridgewater", &compiled)?;
    assert!(linux.contains(manifest));
    assert!(!linux.contains(implementation));
    compiled.insert(manifest.into(), digest(b"manifest"));
    compiled.insert(implementation.into(), digest(b"windows"));
    let windows = inputs("viewer/ridgewater", &compiled)?;
    assert_eq!(windows.len(), linux.len() + 1);
    assert!(windows.contains(implementation));
    Ok(())
}

#[test]
fn stage_nonce_changes_are_allowed_but_content_and_wiring_changes_fail() -> Result<()> {
    let make = |dir: &str| {
        let mut c = capture::Capture::default();
        c.shaders
            .push(json!({"version":1, "entries":[{"name":"paint"}]}));
        c.generated
            .insert(format!("rhi/d3d12/{dir}/manifest.json"), "m".into());
        c.generated
            .insert(format!("rhi/d3d12/{dir}/paint.dxil"), "p".into());
        let module = format!(
            "const PAINT:&[u8]=include_bytes!(\"{dir}/paint.dxil\");\npub const SHADER_MANIFEST:&str=include_str!(\"{dir}/manifest.json\");\n"
        );
        c.generated
            .insert("rhi/d3d12/stage_dxil.rs".into(), digest(module.as_bytes()));
        c
    };
    let a = products(&make("stage-dxil-10-1000"))?;
    let mut b = make("stage-dxil-20-2000");
    assert_eq!(a, products(&b)?);
    b.generated.insert(
        "rhi/d3d12/stage-dxil-20-2000/paint.dxil".into(),
        "other".into(),
    );
    assert_ne!(a, products(&b)?);
    b.shaders[0]["entries"][0]["name"] = json!("wrong");
    assert!(products(&b).is_err());
    Ok(())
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
