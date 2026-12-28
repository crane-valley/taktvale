use super::*;
use std::time::UNIX_EPOCH;

fn clock() -> SystemTime {
    UNIX_EPOCH + 10 * GRACE
}

fn seed(group: &Group, key: &str, age: Duration) -> Result<PathBuf> {
    let data = group.begin(key)?;
    fs::write(data.join("data.bin"), b"sample")?;
    group.complete(key, clock() - age, true)?;
    Ok(data)
}

#[test]
fn cargo_keeps_two_successes_and_everything_under_a_day() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Cargo, "test", true)?;
    let old = seed(&group, "old", 4 * GRACE)?;
    let second = seed(&group, "second", 3 * GRACE)?;
    let newest = seed(&group, "newest", 2 * GRACE)?;
    let plan = sweep(&group, clock(), false)?;
    assert_eq!(
        plan.entries
            .iter()
            .filter(|e| e.status == "eligible")
            .count(),
        1
    );
    assert!(old.exists());
    let report = sweep(&group, clock(), true)?;
    assert_eq!(
        report
            .entries
            .iter()
            .find(|e| e.status == "removed")
            .unwrap()
            .logical_bytes,
        Some(6)
    );
    assert!(!old.exists() && second.is_dir() && newest.is_dir());
    assert!(
        sweep(&group, clock(), true)?
            .entries
            .iter()
            .all(|e| e.status == "recent-generation")
    );
    for i in 1..=3 {
        seed(&group, &format!("fresh-{i}"), Duration::from_secs(i))?;
    }
    let report = sweep(&group, clock(), true)?;
    assert_eq!(
        report
            .entries
            .iter()
            .filter(|e| e.status == "grace-period")
            .count(),
        1
    );
    assert!(!second.exists() && !newest.exists());
    Ok(())
}

#[test]
fn stage_expires_at_the_boundary_but_never_adopts_a_failed_or_changed_run() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "verify", true)?;
    let expired = seed(&group, "expired", GRACE)?;
    let recent = seed(&group, "recent", GRACE - Duration::from_secs(1))?;
    let pinned = seed(&group, "pinned", GRACE)?;
    fs::write(pinned.parent().unwrap().join("KEEP"), "")?;
    let changed = seed(&group, "changed", GRACE)?;
    fs::write(changed.join("save"), "keep")?;
    let failed = group.begin("failed")?;
    let corrupt = seed(&group, "corrupt", GRACE)?;
    fs::write(corrupt.parent().unwrap().join("complete.json"), "partial")?;
    let future = group.begin("future")?;
    group.complete("future", clock() + GRACE, true)?;
    assert!(group.begin("recent").is_err());
    let report = sweep(&group, clock(), true)?;
    assert_eq!(
        report
            .entries
            .iter()
            .filter(|e| e.status == "protected")
            .count(),
        5
    );
    assert!(!expired.exists());
    for p in [recent, pinned, changed, failed, corrupt, future] {
        assert!(p.is_dir());
    }
    Ok(())
}

#[test]
fn rejects_foreign_groups_paths_and_concurrent_use() -> Result<()> {
    let root = tempfile::tempdir()?;
    for s in ["", "..", "a/b", "C:\\x", "dot.", "x:y", "A", "a b"] {
        assert!(store::validate(s).is_err());
    }
    assert!(Group::open(&root.path().join(".."), Kind::Cargo, "tool", true).is_err());
    assert!(Group::open(root.path(), Kind::Cargo, "missing", false).is_err());
    assert!(!root.path().join("taktvale-cargo-missing").exists());
    let other = root.path().join("taktvale-cargo-foreign");
    fs::create_dir(&other)?;
    assert!(Group::open(root.path(), Kind::Cargo, "foreign", true).is_err());
    assert_eq!(fs::read_dir(other)?.count(), 0);
    let group = Group::open(root.path(), Kind::Cargo, "test", true)?;
    let busy = Group::open(root.path(), Kind::Cargo, "test", false)
        .err()
        .unwrap();
    assert!(busy.to_string().contains("busy"));
    let separate = Group::open(root.path(), Kind::Stage, "test", true)?;
    assert_ne!(group.path, separate.path);
    drop(group);
    Group::open(root.path(), Kind::Cargo, "test", false)?;
    Ok(())
}

#[test]
fn only_identical_package_extractions_expire() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "kits", true)?;
    for (key, extraction, kit) in [
        ("action", "fresh install", "taktvale"),
        ("viewer", "install test", "Taktvale"),
        ("changed", "install test", "Taktvale"),
        ("extra", "install test", "Taktvale"),
        ("failed", "fresh install", "taktvale"),
    ] {
        let data = group.begin(key)?;
        let out = group.product(key);
        let copy = out.join(extraction);
        for tree in [out.join(kit), copy.join(kit)] {
            fs::create_dir_all(tree.join("assets"))?;
            fs::write(tree.join("assets/mesh"), "original")?;
        }
        fs::create_dir(out.join("dist"))?;
        fs::write(out.join("dist/package.zip"), "package")?;
        fs::write(out.join("probe.json"), "{}")?;
        if key == "changed" {
            fs::write(copy.join(kit).join("assets/mesh"), "modified")?;
        }
        if key == "extra" {
            fs::write(copy.join("report.log"), "observations")?;
        }
        group.complete(key, clock() - GRACE, key != "failed")?;
        let duplicate = matches!(key, "action" | "viewer");
        assert_eq!(data.join(extraction).is_dir(), duplicate);
        sweep(&group, clock(), true)?;
        assert_eq!(copy.is_dir(), !duplicate);
        assert_eq!(data.exists(), key == "failed");
        assert_eq!(fs::read(out.join(kit).join("assets/mesh"))?, b"original");
        assert_eq!(fs::read(out.join("dist/package.zip"))?, b"package");
        assert_eq!(fs::read(out.join("probe.json"))?, b"{}");
        assert!(group.begin(key).is_err());
    }
    Ok(())
}

#[test]
fn failed_cargo_commands_are_retryable_but_do_not_count_as_successes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Cargo, "dev", true)?;
    let oldest = seed(&group, "oldest", 4 * GRACE)?;
    seed(&group, "newest", 3 * GRACE)?;
    let data = seed(&group, "retry", 2 * GRACE)?;
    let missing = data.join("missing-program");
    assert!(run(&group, "retry", missing.as_os_str(), &[]).is_err());
    assert!(!group.inspect("retry")?.success);
    assert_eq!(group.begin("retry")?, data);
    group.complete("retry", clock() - GRACE, false)?;
    let report = sweep(&group, clock(), true)?;
    let failed = report.entries.iter().find(|e| e.key == "retry").unwrap();
    assert_eq!(failed.status, "protected");
    assert_eq!(failed.reason.as_deref(), Some("Command failed"));
    assert!(oldest.exists());
    assert_eq!(group.begin("retry")?, data);
    assert_eq!(fs::read(data.join("data.bin"))?, b"sample");
    group.complete("retry", clock(), true)?;
    sweep(&group, clock(), true)?;
    assert!(!oldest.exists());
    Ok(())
}

#[test]
fn a_cleanup_error_keeps_the_receipt_and_other_candidates_are_independent() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "verify", true)?;
    let blocked = seed(&group, "blocked", GRACE)?;
    let ok = seed(&group, "other", GRACE)?;
    let report = sweep_with(&group, clock(), true, |key, r| {
        ensure!(key != "blocked", "File in use");
        group.discard(key, r)
    })?;
    assert_eq!(report.entries[0].status, "cleanup-failed");
    assert_eq!(report.entries[0].reason.as_deref(), Some("File in use"));
    assert!(blocked.exists() && !ok.exists());
    sweep(&group, clock(), true)?;
    assert!(!blocked.exists());
    Ok(())
}

#[test]
fn a_partly_removed_tree_stays_visible_without_authorizing_new_contents() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "verify", true)?;
    let data = seed(&group, "partial", GRACE)?;
    let generation = data.parent().unwrap();
    fs::rename(
        generation.join("complete.json"),
        generation.join("removing.json"),
    )?;
    fs::remove_file(data.join("data.bin"))?;
    fs::write(data.join("keep"), "user data")?;
    for apply in [false, true, true] {
        let report = sweep(&group, clock(), apply)?;
        assert_eq!(report.entries[0].status, "cleanup-failed");
        assert_eq!(fs::read(data.join("keep"))?, b"user data");
    }
    Ok(())
}

#[test]
fn invalid_owner_is_never_replaced_and_receipts_are_bound_to_their_key() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "verify", true)?;
    let first = seed(&group, "first", GRACE)?;
    let second = seed(&group, "second", GRACE)?;
    fs::copy(
        first.parent().unwrap().join("complete.json"),
        second.parent().unwrap().join("complete.json"),
    )?;
    let report = sweep(&group, clock(), true)?;
    assert_eq!(report.entries[1].reason.as_deref(), Some("Wrong owner"));
    assert!(second.exists());
    let marker = group.path.join("owner.lock");
    drop(group);
    fs::write(&marker, "foreign")?;
    assert!(Group::open(root.path(), Kind::Stage, "verify", true).is_err());
    assert_eq!(fs::read(marker)?, b"foreign");
    Ok(())
}

#[cfg(windows)]
#[test]
fn rejects_unc_and_drive_relative_paths() {
    for root in [r"\\host\share", r"C:output", r"\\?\UNC\host\share"] {
        let err = Group::open(Path::new(root), Kind::Stage, "test", false)
            .err()
            .unwrap();
        assert!(err.to_string().contains("local drive"));
    }
}

#[test]
fn interrupted_rebuild_and_late_changes_cannot_be_swept() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Cargo, "dev", true)?;
    let data = seed(&group, "reuse", GRACE)?;
    assert_eq!(group.begin("reuse")?, data);
    assert!(data.join("data.bin").exists());
    assert!(group.inspect("reuse").is_err());
    assert!(group.begin("reuse").is_err());
    let other = seed(&group, "other", GRACE)?;
    let saved = group.inspect("other")?;
    fs::write(other.join("data.bin"), "changed")?;
    assert!(group.discard("other", &saved).is_err());
    assert!(group.begin("other").is_err());
    assert!(other.exists());
    Ok(())
}

#[test]
fn unobserved_exit_keeps_both_generations_unsealed() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cargo = Group::open(root.path(), Kind::Cargo, "pack", true)?;
    let stage = Group::open(root.path(), Kind::Stage, "pack", true)?;
    let result = managed(&cargo, "build", |_| {
        managed(&stage, "install", |_| {
            Err(anyhow::anyhow!("lost child").context(UnknownExit))
        })
    });
    assert!(result.unwrap_err().is::<UnknownExit>());
    for (group, key) in [(&stage, "install"), (&cargo, "build")] {
        assert!(group.inspect(key).is_err());
        assert!(group.begin(key).is_err());
        assert_eq!(sweep(group, clock(), true)?.entries[0].status, "protected");
    }
    Ok(())
}

#[test]
fn automatic_keys_only_skip_unfinished_writes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Cargo, "dev", true)?;
    fs::create_dir(group.path.join("g-tree"))?;
    let unfinished = group.begin("tree-1")?;
    assert_eq!(group.default_key("tree")?, "tree-2");
    let warm = seed(&group, "tree-2", GRACE)?;
    let pin = warm.with_file_name("KEEP");
    fs::write(&pin, b"keep")?;
    assert_eq!(group.default_key("tree")?, "tree-2");
    assert!(group.begin("tree-2").is_err());
    fs::remove_file(pin)?;
    fs::write(warm.join("other.bin"), b"late change")?;
    assert_eq!(group.default_key("tree")?, "tree-2");
    assert!(group.begin("tree-2").is_err());
    assert!(group.begin("tree-1").is_err());
    assert!(unfinished.is_dir());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn completion_waits_for_a_late_compiler_but_recovery_does_not() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cargo = Group::open(root.path(), Kind::Cargo, "dev", true)?;
    let data = cargo.begin("retry")?;
    let marker = fs::File::open(data.with_file_name("complete.json"))?;
    marker.try_lock_shared()?;
    assert!(cargo.recover("retry").is_err());
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(75));
        let result = fs::write(data.join("object"), b"last");
        drop(marker);
        result
    });
    let result = cargo.complete("retry", SystemTime::now(), false);
    writer.join().unwrap()?;
    result?;
    let record = cargo.inspect("retry")?;
    assert_eq!(record.bytes, 4);
    assert!(!record.success);
    Ok(())
}

#[test]
fn interrupted_recovery_requires_an_owned_unpinned_cargo_write() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cargo = Group::open(root.path(), Kind::Cargo, "dev", true)?;
    let stage = Group::open(root.path(), Kind::Stage, "dev", true)?;
    let data = cargo.begin("retry")?;
    fs::write(data.join("object"), "preserve")?;
    stage.begin("retry")?;
    assert!(stage.recover("retry").is_err());
    let marker = data.with_file_name("complete.json");
    let tag = fs::read(&marker)?;
    let pin = data.with_file_name("KEEP");
    fs::write(&pin, b"keep")?;
    assert!(cargo.recover("retry").is_err());
    fs::remove_file(pin)?;
    fs::remove_file(&marker)?;
    assert!(cargo.recover("retry").is_err());
    fs::write(&marker, b"wrong owner")?;
    assert!(cargo.recover("retry").is_err());
    fs::write(&marker, tag)?;
    let guard = fs::File::open(&marker)?;
    guard.try_lock_shared()?;
    assert!(cargo.recover("retry").is_err());
    drop(guard);
    cargo.recover("retry")?;
    assert!(!cargo.inspect("retry")?.success);
    assert!(cargo.recover("retry").is_err());
    assert_eq!(
        sweep(&cargo, SystemTime::now() + GRACE, true)?.entries[0].status,
        "protected"
    );
    assert_eq!(data, cargo.begin("retry")?);
    assert_eq!(fs::read(data.join("object"))?, b"preserve");
    Ok(())
}

#[test]
fn commands_isolate_cargo_overrides_and_stale_package_paths() {
    let cmd = child_command(OsStr::new("cargo"));
    for name in [
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "TAKTVALE_STAGE",
    ] {
        assert!(
            cmd.get_envs()
                .any(|(key, value)| key == name && value.is_none())
        );
    }
}

#[cfg(unix)]
#[test]
fn rejects_redirected_root_generation_and_nested_paths() -> Result<()> {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir()?;
    let protected = root.path().join("protected");
    fs::create_dir(&protected)?;
    fs::write(protected.join("original"), "keep")?;
    symlink(&protected, root.path().join("alias"))?;
    for name in ["alias", "alias/", "alias/."] {
        assert!(Group::open(&root.path().join(name), Kind::Stage, "test", true).is_err());
        assert!(!protected.join("taktvale-stage-test").exists());
    }
    let group = Group::open(root.path(), Kind::Stage, "test", true)?;
    let nested = seed(&group, "nested", GRACE)?;
    symlink(&protected, nested.join("link"))?;
    symlink(&protected, group.path.join("g-alias"))?;
    let plan = sweep(&group, clock(), true)?;
    assert_eq!(plan.entries.len(), 2);
    assert!(plan.entries.iter().all(|e| e.status == "protected"));
    assert_eq!(fs::read(protected.join("original"))?, b"keep");
    Ok(())
}

#[cfg(unix)]
#[test]
fn redirected_or_different_installations_stay_outside_expiry() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "export", true)?;
    for key in ["linked", "broken", "permissions"] {
        let data = group.begin(key)?;
        let product = group.product(key);
        let source = product.join("Taktvale");
        let copy = product.join("install test/Taktvale");
        fs::create_dir_all(&source)?;
        fs::create_dir_all(&copy)?;
        fs::write(source.join("run"), "app")?;
        match key {
            "linked" => symlink(source.join("run"), copy.join("run"))?,
            "broken" => symlink("absent", copy.join("run"))?,
            _ => {
                fs::write(copy.join("run"), "app")?;
                fs::set_permissions(source.join("run"), fs::Permissions::from_mode(0o755))?;
                fs::set_permissions(copy.join("run"), fs::Permissions::from_mode(0o644))?;
            }
        }
        group.complete(key, clock() - GRACE, true)?;
        sweep(&group, clock(), true)?;
        assert!(!data.exists());
        assert!(fs::symlink_metadata(copy.join("run")).is_ok());
        assert_eq!(fs::read(source.join("run"))?, b"app");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn unrepresentable_generation_names_cannot_block_other_cleanup() -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Stage, "test", true)?;
    let extra = group.path.join(std::ffi::OsStr::from_bytes(b"g-\xff"));
    fs::create_dir(&extra)?;
    let ok = seed(&group, "valid", GRACE)?;
    let report = sweep(&group, clock(), true)?;
    assert!(report.entries.iter().any(|e| e.status == "protected"));
    assert!(extra.is_dir() && !ok.exists());
    Ok(())
}
