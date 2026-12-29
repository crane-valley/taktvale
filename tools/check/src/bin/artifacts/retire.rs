use super::*;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(super) struct Completion {
    key: String,
    created: bool,
    id: String,
}

fn identity(group: &Path, key: &str, receipt: &Receipt) -> Result<String> {
    // Two runs can finish in the same clock tick without changing any output.
    // Sealing replaces the receipt file even in that case.
    let path = group.join(format!("g-{key}")).join("complete.json");
    let metadata = store::metadata(&path)?;
    // Device numbers can change when a Unix filesystem is remounted.
    let ((_, file), count) = links(&path, &metadata, false)?;
    ensure!(count == 1, "Shared receipt");
    let record = serde_json::to_vec(&(group, receipt, file, metadata.modified()?))?;
    Ok(blake3::hash(&record).to_hex().to_string())
}

pub(super) fn completion(
    report: &Report<'_>,
    key: &str,
    created: bool,
) -> Result<Option<Completion>> {
    let Some(record) = report
        .entries
        .iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| entry.receipt.as_ref())
        .filter(|record| record.success)
    else {
        return Ok(None);
    };
    Ok(Some(Completion {
        key: key.into(),
        created,
        id: identity(report.group, key, record)?,
    }))
}

type FileId = (u64, u64);

#[cfg(unix)]
fn links(_path: &Path, metadata: &fs::Metadata, _exclusive: bool) -> Result<(FileId, u64)> {
    use std::os::unix::fs::MetadataExt;
    Ok(((metadata.dev(), metadata.ino()), metadata.nlink()))
}

#[cfg(windows)]
fn links(path: &Path, _metadata: &fs::Metadata, exclusive: bool) -> Result<(FileId, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = fs::File::options();
    if exclusive {
        options.share_mode(0);
    }
    let file = options.read(true).open(path)?;
    let info = winapi_util::file::information(&file)?;
    Ok((
        (info.volume_serial_number(), info.file_index()),
        info.number_of_links(),
    ))
}

#[cfg(target_os = "linux")]
fn mount(path: &Path) -> Result<u64> {
    use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
    let info = statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::MNT_ID)?;
    ensure!(
        info.stx_mask & StatxFlags::MNT_ID.bits() != 0,
        "Missing mount ID"
    );
    Ok(info.stx_mnt_id)
}

fn check_links(group: &Group, key: &str) -> Result<()> {
    let path = group.generation(key)?;
    #[cfg(target_os = "linux")]
    let expected = {
        let root = mount(group.path.parent().context("Missing store root")?)?;
        ensure!(
            mount(&group.path)? == root && mount(&path)? == root,
            "Mounted generation"
        );
        root
    };
    // Cargo can hard-link outputs within one target. Every name of a
    // multiply linked file must be accounted for in this generation.
    let mut counts = BTreeMap::<FileId, u64>::new();
    let mut todo = vec![path];
    while let Some(dir) = todo.pop() {
        for item in fs::read_dir(dir)? {
            let p = item?.path();
            #[cfg(target_os = "linux")]
            ensure!(mount(&p)? == expected, "Mounted entry in generation");
            let metadata = store::metadata(&p)?;
            if metadata.is_dir() {
                todo.push(p);
            } else {
                let (id, n) = links(&p, &metadata, true)?;
                if n != 1 {
                    let left = counts.entry(id).or_insert(n);
                    *left = left
                        .checked_sub(1)
                        .context("Inconsistent hard link count")?;
                }
            }
        }
    }
    ensure!(
        counts.values().all(|&left| left == 0),
        "File linked outside generation"
    );
    Ok(())
}

pub(super) fn select<'g>(group: &'g Group, key: &str, id: &str, apply: bool) -> Result<Report<'g>> {
    ensure!(
        group.kind == Kind::Cargo,
        "Only Cargo caches can be retired"
    );
    let receipt = group.inspect(key)?;
    ensure!(
        receipt.success && receipt.finished <= SystemTime::now(),
        "Expected a successful build with a valid completion time"
    );
    ensure!(
        identity(&group.path, key, &receipt)? == id,
        "Completion does not match this build"
    );
    #[cfg(target_os = "linux")]
    let _lease = {
        let marker = fs::File::open(group.generation(key)?.join("complete.json"))?;
        marker.try_lock().context("A build may still be running")?;
        marker
    };
    check_links(group, key)?;
    if apply {
        group.discard(key, &receipt)?;
    }
    Ok(Report {
        format: "taktvale.artifacts.v1",
        group: &group.path,
        applied: apply,
        entries: vec![Entry {
            key: key.into(),
            status: if apply { "removed" } else { "ready" },
            logical_bytes: Some(receipt.bytes),
            reason: None,
            receipt: None,
        }],
        completion: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(group: &Group, key: &str, created: bool) -> Result<String> {
        let mut report = sweep(group, SystemTime::now(), false)?;
        assert!(report.completion.is_none());
        report.completion = completion(&report, key, created)?;
        let json = serde_json::to_value(report)?;
        let record = &json["completion"];
        assert_eq!(record["key"], key);
        assert_eq!(record["created"], created);
        Ok(record["id"].as_str().unwrap().to_string())
    }

    #[test]
    fn exact_receipt_removes_one_recent_cache_without_sweeping_the_group() -> Result<()> {
        let root = tempfile::tempdir()?;
        let group = Group::open(root.path(), Kind::Cargo, "checks", true)?;
        let now = SystemTime::now() - Duration::from_secs(1);
        for (key, age) in [("old", 3 * GRACE), ("warm", 2 * GRACE)] {
            group.start(key)?;
            group.complete(key, now - age, true)?;
        }
        let (data, created) = group.start("task")?;
        assert!(created);
        fs::write(data.join("item"), b"object")?;
        fs::hard_link(data.join("item"), data.join("other-name"))?;
        group.complete("task", now, true)?;
        assert!(
            sweep(&group, SystemTime::now(), false)?
                .entries
                .iter()
                .any(|e| e.key == "old" && e.status == "eligible")
        );
        let first = id(&group, "task", created)?;
        let preview = select(&group, "task", &first, false)?;
        assert!(!preview.applied && data.is_dir());
        assert_eq!(preview.entries.len(), 1);
        assert_eq!(preview.entries[0].status, "ready");
        assert_eq!(preview.entries[0].logical_bytes, Some(12));
        assert!(select(&group, "warm", &first, true).is_err());
        let (_, newly_created) = group.start("task")?;
        assert!(!newly_created);
        assert!(select(&group, "task", &first, true).is_err());
        group.complete("task", now + Duration::from_nanos(1), true)?;
        let last = id(&group, "task", newly_created)?;
        assert_ne!(first, last);
        assert!(select(&group, "task", &first, true).is_err());
        let result = select(&group, "task", &last, true)?;
        assert!(result.applied && !data.parent().unwrap().exists());
        assert_eq!(result.entries[0].status, "removed");
        assert!(select(&group, "task", &last, true).is_err());
        for key in ["old", "warm"] {
            assert!(group.inspect(key)?.success);
        }
        Ok(())
    }

    #[test]
    fn only_a_successful_retry_supplies_a_completion_after_failure() -> Result<()> {
        let root = tempfile::tempdir()?;
        let group = Group::open(root.path(), Kind::Cargo, "checks", true)?;
        let (path, created) = group.start("task")?;
        assert!(created);
        group.complete("task", SystemTime::now(), false)?;
        let failed = sweep(&group, SystemTime::now(), false)?;
        assert!(completion(&failed, "task", created)?.is_none());
        let (again, created) = group.start("task")?;
        assert_eq!(path, again);
        assert!(!created);
        group.complete("task", SystemTime::now(), true)?;
        let marker = fs::File::open(path.parent().unwrap().join("complete.json"))?;
        let proof = id(&group, "task", created)?;
        #[cfg(target_os = "linux")]
        marker.try_lock_shared()?;
        #[cfg(any(target_os = "linux", windows))]
        assert!(select(&group, "task", &proof, true).is_err());
        drop(marker);
        select(&group, "task", &proof, true)?;
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn replacing_the_receipt_with_an_identical_copy_invalidates_the_id() -> Result<()> {
        let root = tempfile::tempdir()?;
        let group = Group::open(root.path(), Kind::Cargo, "checks", true)?;
        let path = group.begin("task")?;
        group.complete("task", SystemTime::now(), true)?;
        let original = id(&group, "task", true)?;
        let record = path.parent().unwrap().join("complete.json");
        let saved = root.path().join("previous");
        fs::rename(&record, &saved)?;
        fs::copy(&saved, &record)?;
        assert!(select(&group, "task", &original, true).is_err());
        assert!(path.is_dir());
        Ok(())
    }

    #[test]
    fn retirement_preserves_pinned_changed_shared_and_failed_builds() -> Result<()> {
        let root = tempfile::tempdir()?;
        let group = Group::open(root.path(), Kind::Cargo, "checks", true)?;
        let data = group.begin("task")?;
        let file = data.join("data");
        fs::write(&file, b"keep")?;
        group.complete("task", SystemTime::now(), true)?;
        let proof = id(&group, "task", true)?;
        let pin = data.parent().unwrap().join("KEEP");
        fs::write(&pin, b"")?;
        assert!(select(&group, "task", &proof, true).is_err());
        fs::remove_file(pin)?;
        let external = root.path().join("outside");
        fs::hard_link(&file, &external)?;
        for apply in [false, true] {
            assert!(select(&group, "task", &proof, apply).is_err());
        }
        assert_eq!(fs::read(&external)?, b"keep");
        fs::remove_file(external)?;
        #[cfg(windows)]
        {
            let _reader = fs::File::open(&file)?;
            assert!(select(&group, "task", &proof, true).is_err());
        }
        select(&group, "task", &proof, false)?;
        fs::write(data.join("extra"), b"unknown")?;
        assert!(select(&group, "task", &proof, true).is_err());
        assert_eq!(fs::read(&file)?, b"keep");
        for (key, time, success) in [
            ("failed", SystemTime::now(), false),
            ("future", SystemTime::now() + GRACE, true),
        ] {
            let path = group.begin(key)?;
            group.complete(key, time, success)?;
            let token = identity(&group.path, key, &group.inspect(key)?)?;
            assert!(select(&group, key, &token, true).is_err());
            assert!(path.exists());
        }
        Ok(())
    }

    #[test]
    fn cli_requires_the_exact_store_an_idle_cargo_group_and_explicit_confirmation() -> Result<()> {
        let first = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let now = SystemTime::now();
        let mut args = vec![
            OsString::from("retire"),
            first.path().into(),
            "cargo".into(),
            "checks".into(),
            "task".into(),
        ];
        let group = Group::open(first.path(), Kind::Cargo, "checks", true)?;
        let path = group.begin("task")?;
        group.complete("task", now, true)?;
        let proof = id(&group, "task", true)?;
        args.push(proof.clone().into());
        args.push("--unused".into());
        assert!(dispatch(&args).is_err());
        drop(group);
        for (store, kind) in [(other.path(), Kind::Cargo), (first.path(), Kind::Stage)] {
            let group = Group::open(store, kind, "checks", true)?;
            let other_path = group.begin("task")?;
            group.complete("task", now, true)?;
            drop(group);
            args[1] = store.into();
            args[2] = kind.name().into();
            assert!(dispatch(&args).is_err());
            assert!(other_path.exists());
        }
        args[2] = "cargo".into();
        args[6] = "--force".into();
        assert!(dispatch(&args).is_err());
        dispatch(&args[..6])?;
        assert!(path.exists());
        args[6] = "--unused".into();
        dispatch(&args)?;
        assert!(!path.exists());
        Ok(())
    }
}
