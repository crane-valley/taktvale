use super::*;
use std::{
    fs::File,
    io::{ErrorKind, Read, Write},
    path::Component,
};

pub(super) fn validate(s: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "Expected 1 to 64 lowercase ASCII letters, digits or hyphens"
    );
    Ok(())
}

fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("Inspect {}", path.display())),
    }
}

pub(super) fn metadata(path: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path).with_context(|| format!("Inspect {}", path.display()))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "Reparse point: {}",
            path.display()
        );
    }
    ensure!(
        m.is_file() || m.is_dir(),
        "Unexpected entry: {}",
        path.display()
    );
    Ok(m)
}

fn directory(path: &Path) -> Result<()> {
    ensure!(
        metadata(path)?.is_dir(),
        "Expected directory: {}",
        path.display()
    );
    Ok(())
}

fn local_directory(parent: &Path, path: &Path) -> Result<()> {
    directory(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            metadata(parent)?.dev() == metadata(path)?.dev(),
            "Filesystem boundary: {}",
            path.display()
        );
    }
    #[cfg(not(unix))]
    let _ = parent;
    Ok(())
}

fn check_parents(path: &Path) -> Result<()> {
    for p in path.ancestors() {
        directory(p)?;
    }
    Ok(())
}

pub(super) fn read(file: &File) -> Result<Vec<u8>> {
    const LIMIT: u64 = 4096;
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= LIMIT as usize, "Oversized metadata");
    Ok(data)
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    format: String,
    group: String,
    key: String,
    pub(super) success: bool,
    pub(super) finished: SystemTime,
    pub(super) bytes: u64,
    tree: String,
}

// The group belongs to one local user. Fingerprint names, types, lengths and
// modification times to protect unexpected additions without hashing large binaries.
fn inventory(generation: &Path) -> Result<(u64, String)> {
    let base = generation.join("data");
    local_directory(generation, &base)?;
    fingerprint(&base, false)
}

fn fingerprint(base: &Path, contents: bool) -> Result<(u64, String)> {
    let mut todo = vec![base.to_owned()];
    let mut hash = blake3::Hasher::new();
    let mut bytes = 0u64;
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(unix)]
    let device = metadata(base)?.dev();
    while let Some(path) = todo.pop() {
        let mut paths = fs::read_dir(&path)?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.sort_unstable();
        for p in paths {
            let m = metadata(&p)?;
            #[cfg(unix)]
            ensure!(m.dev() == device, "Filesystem boundary: {}", p.display());
            let name = p
                .strip_prefix(base)?
                .to_str()
                .with_context(|| format!("Non-UTF-8 path: {}", p.display()))?;
            if contents {
                hash.update(&serde_json::to_vec(&(name, m.is_dir()))?);
                #[cfg(unix)]
                hash.update(&(m.mode() & 0o777).to_le_bytes());
                if m.is_file() {
                    let mut file = blake3::Hasher::new();
                    let read = std::io::copy(&mut File::open(&p)?, &mut file)?;
                    ensure!(read == m.len(), "Changed package size");
                    hash.update(file.finalize().as_bytes());
                }
            } else {
                hash.update(&serde_json::to_vec(&(
                    name,
                    m.is_dir(),
                    m.len(),
                    m.modified()?,
                ))?);
            }
            if m.is_dir() {
                todo.push(p);
            } else {
                bytes = bytes.checked_add(m.len()).context("Byte count overflow")?;
            }
        }
    }
    Ok((bytes, hash.finalize().to_hex().to_string()))
}

pub(super) struct Group {
    pub(super) kind: Kind,
    pub(super) path: PathBuf,
    name: String,
    _lock: File,
}

#[cfg(target_os = "linux")]
fn publish(root: &Path, path: &Path, tag: &[u8]) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let scratch = tempfile::Builder::new()
        .prefix(".taktvale-")
        .tempdir_in(root)?;
    {
        let mut owner = File::create_new(scratch.path().join("owner.lock"))?;
        owner.write_all(tag)?;
        owner.sync_all()?;
    }
    renameat_with(CWD, scratch.path(), CWD, path, RenameFlags::NOREPLACE)?;
    let _ = scratch.keep();
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn publish(root: &Path, path: &Path, tag: &[u8]) -> Result<()> {
    // On Windows rename can replace an empty directory. Reserve the name
    // first. An interruption before publication leaves an unowned directory.
    let mut owner = tempfile::NamedTempFile::new_in(root)?;
    owner.write_all(tag)?;
    owner.as_file().sync_all()?;
    fs::create_dir(path)?;
    owner.persist_noclobber(path.join("owner.lock"))?;
    Ok(())
}

impl Group {
    pub(super) fn open(root: &Path, kind: Kind, group: &str, create: bool) -> Result<Self> {
        validate(group)?;
        ensure!(
            !root.as_os_str().is_empty() && !root.components().any(|c| c == Component::ParentDir),
            "Use a local path without .."
        );
        #[cfg(windows)]
        ensure!(
            !matches!(root.components().next(), Some(Component::Prefix(_))) || root.is_absolute(),
            "Use a local drive with an absolute path"
        );
        // Strip trailing separators and dot components before lstat so it
        // checks the last directory itself even after shell completion.
        let root: PathBuf = std::path::absolute(root)?.components().collect();
        #[cfg(windows)]
        {
            use std::path::Prefix;
            ensure!(
                matches!(root.components().next(), Some(Component::Prefix(p))
                    if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))),
                "Use a local drive for scratch storage"
            );
        }
        check_parents(&root)?;
        let name = format!("taktvale-{}-{group}", kind.name());
        let path = root.join(&name);
        let tag = format!("taktvale.artifacts.v1\n{name}\n");
        if create && !present(&path)? {
            publish(&root, &path, tag.as_bytes())?;
        }
        local_directory(&root, &path)?;
        let marker = path.join("owner.lock");
        ensure!(metadata(&marker)?.is_file(), "Expected an ownership file");
        let lock = File::options().read(true).write(true).open(&marker)?;
        lock.try_lock()
            .context("Group is busy or cannot be locked")?;
        ensure!(read(&lock)? == tag.as_bytes(), "Not a managed group");
        Ok(Self {
            kind,
            path,
            name,
            _lock: lock,
        })
    }

    pub(super) fn generation(&self, key: &str) -> Result<PathBuf> {
        validate(key)?;
        check_parents(&self.path)?;
        Ok(self.path.join(format!("g-{key}")))
    }

    fn pending_tag(&self, key: &str) -> String {
        serde_json::json!({"format":"taktvale.pending.v1","group":self.name,"key":key}).to_string()
    }

    // The pending marker and receipt occupy the same slot. A failed write
    // leaves its predecessor intact. A killed writer's temporary file lives
    // outside the generation and can never be mistaken for a receipt.
    fn publish_state(
        &self,
        path: &Path,
        replace: bool,
        write: impl FnOnce(&mut File) -> Result<()>,
    ) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.path)?;
        write(file.as_file_mut())?;
        file.as_file().sync_all()?;
        let state = path.join("complete.json");
        if replace {
            file.persist(state)?;
        } else {
            file.persist_noclobber(state)?;
        }
        #[cfg(target_os = "linux")]
        File::open(path)?.sync_all()?;
        Ok(())
    }

    fn unfinished(&self, path: &Path, key: &str) -> Result<bool> {
        local_directory(&self.path, path)?;
        for item in fs::read_dir(path)? {
            let name = item?.file_name();
            if name != "data" && name != "complete.json" {
                return Ok(false);
            }
        }
        let data = path.join("data");
        if present(&data)? {
            local_directory(path, &data)?;
        }
        let state = path.join("complete.json");
        if !present(&state)? {
            return Ok(true);
        }
        ensure!(metadata(&state)?.is_file(), "Expected a build record");
        Ok(read(&File::open(state)?)? == self.pending_tag(key).as_bytes())
    }

    // An interrupted launcher can leave a child writing to data. Only automatic
    // keys may step past an unsealed generation. No existing tree is adopted.
    pub(super) fn default_key(&self, base: &str) -> Result<String> {
        ensure!(self.kind == Kind::Cargo, "Expected a Cargo group");
        let mut key = base.to_owned();
        for n in 1u64.. {
            let path = self.generation(&key)?;
            if !present(&path)? || !self.unfinished(&path, &key)? {
                break;
            }
            eprintln!("Unfinished generation stays protected: {}", path.display());
            key = format!("{base}-{n}");
        }
        Ok(key)
    }

    pub(super) fn check_fresh_stage(&self, key: &str) -> Result<()> {
        ensure!(self.kind == Kind::Stage, "Expected an installation group");
        ensure!(
            !present(&self.generation(key)?)? && !present(&self.product(key))?,
            "Stage or product path already in use. Choose a fresh key"
        );
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn begin(&self, key: &str) -> Result<PathBuf> {
        Ok(self.start(key)?.0)
    }

    pub(super) fn start(&self, key: &str) -> Result<(PathBuf, bool)> {
        let path = self.generation(key)?;
        if self.kind == Kind::Stage {
            self.check_fresh_stage(key)?;
        }
        let reuse = match fs::create_dir(&path) {
            Ok(()) => {
                fs::create_dir(path.join("data"))?;
                false
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists && self.kind == Kind::Cargo => {
                self.inspect(key).context(
                    "Pinned, changed or unfinished build. Inspect it and choose a fresh key (TAKTVALE_BUILD_KEY for project commands)",
                )?;
                check_interrupt()?;
                true
            }
            Err(e) => return Err(e.into()),
        };
        if self.kind == Kind::Cargo {
            self.publish_state(&path, reuse, |file| {
                file.write_all(self.pending_tag(key).as_bytes())?;
                Ok(())
            })?;
        }
        Ok((path.join("data"), !reuse))
    }

    // A surviving Linux child can keep recovery blocked even after the
    // launcher loses its group lock. A program may close inherited handles,
    // so a free lock alone never authorizes recovery.
    #[cfg(target_os = "linux")]
    pub(super) fn writer(&self, key: &str) -> Result<Option<File>> {
        if self.kind == Kind::Stage {
            return Ok(None);
        }
        let file = File::open(self.generation(key)?.join("complete.json"))?;
        file.try_lock_shared()?;
        rustix::io::fcntl_setfd(&file, rustix::io::FdFlags::empty())?;
        Ok(Some(file))
    }

    pub(super) fn recover(&self, key: &str) -> Result<()> {
        ensure!(
            self.kind == Kind::Cargo,
            "Only Cargo builds can be recovered"
        );
        let path = self.generation(key)?;
        ensure!(
            self.unfinished(&path, key)?,
            "Expected an unfinished build without a pin"
        );
        self.seal(key, SystemTime::now(), false, Duration::ZERO)
    }

    pub(super) fn product(&self, key: &str) -> PathBuf {
        self.path.join(format!("product-{key}"))
    }

    // Only the packagers' verified extraction is disposable. The original kit,
    // archive and probe output keep their paths outside the generation.
    fn collect_extraction(&self, key: &str, generation: &Path) -> Result<()> {
        let product = self.product(key);
        let data = generation.join("data");
        local_directory(generation, &data)?;
        if !present(&product)? {
            return Ok(());
        }
        local_directory(&self.path, &product)?;
        let mut pair = None;
        for (test, kit) in [("fresh install", "taktvale"), ("install test", "Taktvale")] {
            let extracted = product.join(test);
            let original = product.join(kit);
            if !present(&extracted)? || !present(&original)? {
                continue;
            }
            local_directory(&product, &original)?;
            local_directory(&product, &extracted)?;
            let entries = fs::read_dir(&extracted)?.collect::<std::io::Result<Vec<_>>>()?;
            if entries.len() != 1 || entries[0].file_name() != kit {
                continue;
            }
            let copy = extracted.join(kit);
            local_directory(&extracted, &copy)?;
            if fingerprint(&original, true)? == fingerprint(&copy, true)? {
                let dest = data.join(test);
                ensure!(!present(&dest)?, "Extraction destination in use");
                ensure!(pair.is_none(), "Ambiguous package layout");
                pair = Some((extracted, dest));
            }
        }
        if let Some((extracted, dest)) = pair {
            fs::rename(extracted, dest)?;
        }
        Ok(())
    }

    pub(super) fn complete(&self, key: &str, finished: SystemTime, success: bool) -> Result<()> {
        self.seal(key, finished, success, Duration::from_secs(2))
    }

    fn seal(&self, key: &str, finished: SystemTime, success: bool, grace: Duration) -> Result<()> {
        let path = self.generation(key)?;
        local_directory(&self.path, &path)?;
        let pending = path.join("complete.json");
        if self.kind == Kind::Cargo {
            ensure!(metadata(&pending)?.is_file(), "Expected a pending marker");
            let file = File::options().read(true).write(true).open(&pending)?;
            // Cargo can exit before its compilers and before the interrupt
            // handler runs. Allow a bounded drain only after observing exit.
            let deadline = std::time::Instant::now() + grace;
            loop {
                match file.try_lock() {
                    Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    result => break result.context("A build may still be running")?,
                }
            }
            ensure!(
                read(&file)? == self.pending_tag(key).as_bytes(),
                "Wrong pending owner"
            );
            // Windows cannot replace a record while this handle is open.
            // The group lock still excludes new writers through publication.
        }
        if self.kind == Kind::Stage
            && success
            && let Err(e) = self.collect_extraction(key, &path)
        {
            eprintln!(
                "Left the extraction with {}: {e:#}",
                self.product(key).display()
            );
        }
        let (bytes, tree) = inventory(&path)?;
        let record = Receipt {
            format: "taktvale.generation.v1".into(),
            group: self.name.clone(),
            key: key.into(),
            success,
            finished,
            bytes,
            tree,
        };
        self.publish_state(&path, self.kind == Kind::Cargo, |file| {
            serde_json::to_writer(file, &record)?;
            Ok(())
        })
    }

    pub(super) fn inspect(&self, key: &str) -> Result<Receipt> {
        let path = self.generation(key)?;
        local_directory(&self.path, &path)?;
        for item in fs::read_dir(&path)? {
            let name = item?.file_name();
            if name == "removing.json" {
                return Err(anyhow::Error::msg(InterruptedRemoval));
            }
            ensure!(
                name == "data" || name == "complete.json",
                "Pinned or unexpected generation contents"
            );
        }
        let receipt = path.join("complete.json");
        ensure!(metadata(&receipt)?.is_file(), "Expected a completion file");
        let contents = read(&File::open(&receipt)?)?;
        ensure!(
            contents != self.pending_tag(key).as_bytes(),
            "Unfinished build. Check all writers before using artifacts recover"
        );
        let record: Receipt = serde_json::from_slice(&contents)?;
        ensure!(
            record.format == "taktvale.generation.v1"
                && record.group == self.name
                && record.key == key,
            "Wrong owner"
        );
        let (bytes, tree) = inventory(&path)?;
        ensure!(
            bytes == record.bytes && tree == record.tree,
            "Changed contents"
        );
        Ok(record)
    }

    pub(super) fn discard(&self, key: &str, before: &Receipt) -> Result<()> {
        self.discard_checked(key, before, || Ok(None))
    }

    pub(super) fn discard_checked(
        &self,
        key: &str,
        before: &Receipt,
        verify: impl FnOnce() -> Result<Option<File>>,
    ) -> Result<()> {
        ensure!(
            before.success && &self.inspect(key)? == before,
            "Generation changed during planning"
        );
        let path = self.generation(key)?;
        let complete = path.join("complete.json");
        let removing = path.join("removing.json");
        let _lease = verify()?;
        fs::rename(&complete, &removing)?;
        if let Err(e) = fs::remove_dir_all(path.join("data")) {
            // A retry is safe only while the original inventory still matches.
            if inventory(&path)
                .is_ok_and(|(bytes, hash)| bytes == before.bytes && hash == before.tree)
            {
                fs::rename(&removing, complete)?;
            }
            return Err(e.into());
        }
        fs::remove_file(removing)?;
        fs::remove_dir(path)?;
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct InterruptedRemoval;

impl std::fmt::Display for InterruptedRemoval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Incomplete removal. Inspect the remaining files manually")
    }
}

#[cfg(test)]
#[test]
fn a_failed_record_write_preserves_the_last_complete_state() -> Result<()> {
    let root = tempfile::tempdir()?;
    let group = Group::open(root.path(), Kind::Cargo, "dev", true)?;
    let data = group.begin("build")?;
    let path = data.parent().unwrap();
    let fail = |file: &mut File| -> Result<()> {
        file.write_all(b"{")?;
        Err(std::io::Error::from(ErrorKind::StorageFull).into())
    };
    assert!(group.publish_state(path, true, fail).is_err());
    assert_eq!(group.default_key("build")?, "build-1");
    group.recover("build")?;
    let previous = group.inspect("build")?;
    assert!(group.publish_state(path, true, fail).is_err());
    assert_eq!(group.inspect("build")?, previous);
    assert_eq!(group.default_key("build")?, "build");
    assert_eq!(group.begin("build")?, data);
    Ok(())
}

#[cfg(test)]
#[test]
fn publishing_never_replaces_an_empty_directory() -> Result<()> {
    let root = tempfile::tempdir()?;
    let existing = root.path().join("existing");
    fs::create_dir(&existing)?;
    assert!(publish(root.path(), &existing, b"new").is_err());
    assert_eq!(fs::read_dir(existing)?.count(), 0);
    Ok(())
}
