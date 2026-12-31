use super::*;
use std::{io::BufReader, os::unix::fs::symlink, path::PathBuf};
use tempfile::TempDir;

pub struct Toolchain {
    pub rattle: PathBuf,
    pub evidence: Value,
    private: Option<TempDir>,
}

fn check_host(probe: &Path) -> Result<()> {
    let status = Command::new("bash")
        .arg("--")
        .arg(probe)
        .status()
        .context("Cannot run Rattle host probe")?;
    ensure!(status.success(), "Rattle host probe failed: {status}");
    Ok(())
}

impl Toolchain {
    pub fn retain(&mut self, keep: bool) {
        if let Some(private) = &mut self.private {
            private.disable_cleanup(keep);
        }
    }
}

fn pin<'a>(lock: &'a str, name: &str) -> Result<&'a str> {
    let mut values = lock.lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key == name).then_some(value)
    });
    let value = values.next().with_context(|| format!("Missing {name}"))?;
    ensure!(values.next().is_none(), "Duplicate {name}");
    Ok(value)
}

fn verify(file: &Path, expected: &str) -> Result<()> {
    let mut digest = Sha256::new();
    std::io::copy(&mut BufReader::new(fs::File::open(file)?), &mut digest)?;
    ensure!(
        format!("{:x}", digest.finalize()) == expected,
        "Digest mismatch: {}",
        file.display()
    );
    Ok(())
}

fn unpack(archive: &Path, dest: &Path, members: &[&str]) -> Result<()> {
    ensure!(
        Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(dest)
            .args(members)
            .status()?
            .success(),
        "Cannot extract {}",
        archive.display()
    );
    Ok(())
}

fn mode(suite: &str, bundle: bool) -> Result<&'static str> {
    match (suite, bundle) {
        ("fast" | "ci", true) => Ok("take"),
        ("fast", false) => anyhow::bail!("Fast checks need the pinned bundle"),
        (_, false) => Ok("off"),
        _ => anyhow::bail!("Only fast and ci may reuse library proofs"),
    }
}

pub fn prepare(
    suite: &str,
    root: &Path,
    original: &Path,
    dest: &Path,
    bundle: Option<&Path>,
) -> Result<Toolchain> {
    let mode = mode(suite, bundle.is_some())?;
    let Some(bundle) = bundle else {
        check_host(&original.join("bootstrap/check-host.sh"))?;
        return Ok(Toolchain {
            rattle: original.to_owned(),
            evidence: json!({"mode": mode}),
            private: None,
        });
    };
    let lock = fs::read_to_string(root.join("toolchain.lock"))?;
    let revision = pin(&lock, "RATTLE_REV")?;
    let recipe = pin(&lock, "RATTLE_RECIPE")?;
    let bundle_sha = pin(&lock, "RATTLE_BUNDLE_SHA")?;
    let proofs_sha = pin(&lock, "RATTLE_PROOFS_SHA")?;
    let platform = pin(&lock, "RATTLE_PLATFORM")?;
    let compiler_sha = pin(&lock, "RATTLE_COMPILER_SHA")?;
    let original = std::path::absolute(original)?;
    let parent = original.parent().context("Missing revision")?;
    ensure!(parent.ends_with(revision), "Unexpected Rattle source");

    // Hash a private snapshot so a replaced download cannot change what tar reads.
    let private = tempfile::Builder::new()
        .prefix("toolchain-")
        .tempdir_in(dest)?;
    let archive = private.path().join("bundle.tar.gz");
    fs::copy(bundle, &archive).with_context(|| bundle.display().to_string())?;
    verify(&archive, bundle_sha)?;
    let rattle = private.path().join("rattle");
    let build = rattle.join("build");
    fs::create_dir_all(&build)?;
    unpack(
        &archive,
        &build,
        &["BUILD-INFO", "rattle", "check-host.sh", "checked.tar.gz"],
    )?;
    fs::remove_file(archive)?;
    let info = fs::read_to_string(build.join("BUILD-INFO"))?;
    ensure!(
        pin(&info, "source")? == revision
            && pin(&info, "recipe")? == recipe
            && pin(&info, "platform")? == platform,
        "Unexpected Rattle source, recipe or platform"
    );
    let probe = build.join("check-host.sh");
    ensure!(
        fs::read(&probe)? == fs::read(original.join("bootstrap/check-host.sh"))?,
        "Unexpected Rattle host probe"
    );
    verify(&build.join("rattle"), compiler_sha)?;
    let proofs = build.join("checked.tar.gz");
    verify(&proofs, proofs_sha)?;
    check_host(&probe)?;
    unpack(&proofs, &build, &["checked"])?;
    fs::remove_file(proofs)?;

    // The Bazel module looks for build/checked beside its sources. Keep the
    // shared bootstrap and earlier proof runs out of this build.
    for name in ["antt", "x86-model"] {
        symlink(parent.join(name), private.path().join(name))?;
    }
    for entry in fs::read_dir(original)? {
        let entry = entry?;
        let name = entry.file_name();
        if name != "build" && !name.as_encoded_bytes().starts_with(b"bazel-") {
            symlink(entry.path(), rattle.join(name))?;
        }
    }
    Ok(Toolchain {
        rattle,
        evidence: json!({"mode":mode, "recipe":recipe, "bundle_sha256":bundle_sha, "proofs_sha256":proofs_sha}),
        private: Some(private),
    })
}

#[test]
fn independent_suites_never_use_records() -> Result<()> {
    for suite in ["all", "probes", "combat", "room", "contact", "movement"] {
        assert!(mode(suite, true).is_err());
        assert_eq!(mode(suite, false)?, "off");
    }
    assert!(mode("fast", false).is_err());
    assert_eq!(mode("fast", true)?, "take");
    assert_eq!(mode("ci", false)?, "off");
    assert_eq!(mode("ci", true)?, "take");
    Ok(())
}

#[test]
fn a_verified_bundle_must_match_the_pins_and_host_probe() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path();
    let original = path.join("rev/rattle");
    let probe = original.join("bootstrap/check-host.sh");
    fs::create_dir_all(original.join("bootstrap"))?;
    fs::write(&probe, b"exit 0\n")?;
    fs::copy(&probe, path.join("check-host.sh"))?;
    fs::write(path.join("rattle"), b"other")?;
    fs::write(
        path.join("BUILD-INFO"),
        "source=rev\nrecipe=recipe\nplatform=linux-x86_64-v3\n",
    )?;
    fs::create_dir(path.join("checked"))?;
    fs::write(path.join("checked/record"), b"proof")?;
    let tar = |args: &[&str]| {
        Command::new("tar")
            .current_dir(path)
            .arg("-czf")
            .args(args)
            .status()
    };
    ensure!(tar(&["checked.tar.gz", "checked", "rattle"])?.success());
    fs::write(path.join("rattle"), b"compiler")?;
    let package = || {
        tar(&[
            "bundle",
            "BUILD-INFO",
            "rattle",
            "check-host.sh",
            "checked.tar.gz",
        ])
    };
    ensure!(package()?.success());
    let bundle = path.join("bundle");
    let lock = path.join("toolchain.lock");
    let compiler = hash(&path.join("rattle"))?;
    let proofs = hash(&path.join("checked.tar.gz"))?;
    let bundle_sha = hash(&bundle)?;
    let pins = format!(
        "RATTLE_REV=rev\nRATTLE_RECIPE=recipe\nRATTLE_PLATFORM=linux-x86_64-v3\n\
         RATTLE_BUNDLE_SHA={bundle_sha}\nRATTLE_COMPILER_SHA={compiler}\nRATTLE_PROOFS_SHA={proofs}\n",
    );
    let load = |suite| prepare(suite, path, &original, path, Some(&bundle));
    for (stale, cause) in [
        (
            pins.replace("linux-x86_64-v3", "linux-x86_64-avx2"),
            "platform",
        ),
        (pins.replace("=recipe", "=other"), "recipe"),
        (pins.replace(&compiler, &proofs), "Digest mismatch"),
        (pins.replace(&proofs, &compiler), "Digest mismatch"),
    ] {
        fs::write(&lock, stale)?;
        assert!(load("fast").is_err_and(|e| e.to_string().contains(cause)));
    }
    fs::write(&lock, &pins)?;
    fs::write(&probe, b"other")?;
    assert!(load("ci").is_err_and(|e| e.to_string().contains("host probe")));
    fs::write(&probe, b"exit 0\n")?;
    let mut snapshot = load("fast")?;
    assert_eq!(
        snapshot.evidence,
        json!({"mode":"take","recipe":"recipe","bundle_sha256":bundle_sha,"proofs_sha256":proofs})
    );
    assert_eq!(
        fs::read(snapshot.rattle.join("build/checked/record"))?,
        b"proof"
    );
    assert_eq!(fs::read(snapshot.rattle.join("build/rattle"))?, b"compiler");
    assert!(!original.join("build").exists());
    let private = snapshot.rattle.clone();
    snapshot.retain(true);
    snapshot.retain(false);
    drop(snapshot);
    assert!(!private.exists());

    let failed = run("fast", path, &original, "1", Some(&bundle));
    assert!(failed.is_err_and(|e| e.downcast_ref::<std::io::Error>().is_some()));
    let evidence = fs::read_dir(path)?
        .flatten()
        .find(|entry| entry.file_name().as_encoded_bytes().starts_with(b"fast-"))
        .context("Expected evidence from failed staging")?;
    assert!(
        fs::read_dir(evidence.path())?
            .flatten()
            .any(|d| d.path().join("rattle/build/rattle").is_file())
    );

    fs::write(&probe, b"exit 47\n")?;
    fs::copy(&probe, path.join("check-host.sh"))?;
    ensure!(package()?.success());
    fs::write(&lock, pins.replace(&bundle_sha, &hash(&bundle)?))?;
    assert!(load("fast").is_err_and(|e| e.to_string().contains("host probe failed")));
    Ok(())
}

#[test]
fn direct_builds_require_a_supported_host_before_staging() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let rattle = root.join("rev/rattle");
    fs::create_dir_all(rattle.join("bootstrap"))?;
    fs::write(rattle.join("bootstrap/check-host.sh"), "exit 47\n")?;
    let result = run("combat", root, &rattle, "1", None);
    assert!(result.is_err_and(|e| e.to_string().contains("host probe")));
    assert_eq!(fs::read_dir(root)?.count(), 1);
    Ok(())
}

#[test]
fn bad_downloads_fail_before_extraction() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path();
    let lock = path.join("toolchain.lock");
    let pins = "RATTLE_REV=rev\nRATTLE_RECIPE=recipe\nRATTLE_BUNDLE_SHA=wrong\n\
                RATTLE_PROOFS_SHA=wrong\nRATTLE_PLATFORM=linux-x86_64-v3\nRATTLE_COMPILER_SHA=wrong\n";
    let bundle = path.join("bundle");
    for line in pins.lines() {
        let key = line.split_once('=').unwrap().0;
        fs::write(&lock, pins.replace(line, ""))?;
        let result = run("fast", path, &path.join("rev/rattle"), "1", Some(&bundle));
        assert!(result.is_err_and(|e| e.to_string() == format!("Missing {key}")));
        assert_eq!(fs::read_dir(path)?.count(), 1);
    }
    fs::write(&lock, pins)?;
    fs::write(&bundle, b"invalid")?;
    let result = run("fast", path, &path.join("rev/rattle"), "1", Some(&bundle));
    assert!(result.is_err_and(|e| e.to_string().contains("Digest mismatch")));
    assert_eq!(fs::read_dir(path)?.count(), 2);
    assert!(pin("key=one\nkey=two", "key").is_err());
    Ok(())
}
