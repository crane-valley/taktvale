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

fn metadata(path: &Path) -> Result<fs::Metadata> {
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

fn read(file: &File) -> Result<Vec<u8>> {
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

    fn generation(&self, key: &str) -> Result<PathBuf> {
        validate(key)?;
        check_parents(&self.path)?;
        Ok(self.path.join(format!("g-{key}")))
    }

    pub(super) fn begin(&self, key: &str) -> Result<PathBuf> {
        let path = self.generation(key)?;
        if self.kind == Kind::Stage {
            ensure!(
                !present(&self.product(key))?,
                "Product path already in use. Choose a fresh key"
            );
        }
        match fs::create_dir(&path) {
            Ok(()) => fs::create_dir(path.join("data"))?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists && self.kind == Kind::Cargo => {
                self.inspect(key).context(
                    "Pinned, changed or unfinished build. Inspect it and use a fresh key",
                )?;
                // An interrupted process must never leave an eligible receipt.
                fs::remove_file(path.join("complete.json"))?;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(path.join("data"))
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
        let path = self.generation(key)?;
        local_directory(&self.path, &path)?;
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
        let mut file = File::create_new(path.join("complete.json"))?;
        file.write_all(&serde_json::to_vec(&record)?)?;
        file.sync_all()?;
        Ok(())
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
        let record: Receipt = serde_json::from_slice(&read(&File::open(&receipt)?)?)?;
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
        ensure!(
            before.success && &self.inspect(key)? == before,
            "Generation changed during planning"
        );
        let path = self.generation(key)?;
        let complete = path.join("complete.json");
        let removing = path.join("removing.json");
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
fn publishing_never_replaces_an_empty_directory() -> Result<()> {
    let root = tempfile::tempdir()?;
    let existing = root.path().join("existing");
    fs::create_dir(&existing)?;
    assert!(publish(root.path(), &existing, b"new").is_err());
    assert_eq!(fs::read_dir(existing)?.count(), 0);
    Ok(())
}
