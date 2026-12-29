use crate::{Identity, MAX_PAYLOAD};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const BUFFER: usize = 64 * 1024;
const MAX_RANGE: usize = 1024 * 1024;
static NONCE: AtomicU64 = AtomicU64::new(0);

fn reject_link(meta: &Metadata) -> Result<()> {
    ensure!(!meta.file_type().is_symlink(), "Path is a symbolic link");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Path is a Windows reparse point"
        );
    }
    Ok(())
}

fn local_drive(prefix: std::path::Prefix<'_>) -> bool {
    matches!(
        prefix,
        std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
    )
}

#[cfg(windows)]
fn reject_stream(name: &std::ffi::OsStr) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    ensure!(
        !name.encode_wide().any(|unit| unit == u16::from(b':')),
        "Windows alternate data streams are forbidden"
    );
    Ok(())
}

pub(crate) fn directory(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_absolute(),
        "Directory must be an explicit absolute path"
    );
    let mut prefix = PathBuf::new();
    for component in path.components() {
        ensure!(
            !matches!(component, Component::ParentDir | Component::CurDir),
            "Relative components are forbidden"
        );
        #[cfg(windows)]
        if let Component::Normal(name) = component {
            reject_stream(name)?;
        }
        prefix.push(component);
        if let Component::Prefix(value) = component {
            ensure!(local_drive(value.kind()), "Expected a local drive path");
            continue;
        }
        let metadata = fs::symlink_metadata(&prefix)
            .with_context(|| format!("Inspect {}", prefix.display()))?;
        reject_link(&metadata).with_context(|| format!("Inspect {}", prefix.display()))?;
        ensure!(
            metadata.is_dir(),
            "Expected a directory at {}",
            prefix.display()
        );
    }
    let canonical = fs::canonicalize(path)?;
    #[cfg(windows)]
    ensure!(
        matches!(canonical.components().next(), Some(Component::Prefix(prefix)) if local_drive(prefix.kind())),
        "Expected a canonical local drive path"
    );
    Ok(canonical)
}

pub(crate) fn regular(path: &Path) -> Result<File> {
    #[cfg(windows)]
    reject_stream(path.file_name().context("Expected a file name")?)?;

    let info = fs::symlink_metadata(path)?;
    reject_link(&info)?;
    ensure!(
        info.is_file(),
        "Expected a regular file at {}",
        path.display()
    );
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT opens the leaf itself for inspection.
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        File::options()
            .read(true)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(path)?
    };
    #[cfg(not(windows))]
    let file = File::open(path)?;
    let opened = file.metadata()?;
    reject_link(&opened)?;
    ensure!(opened.is_file(), "Opened file is not regular");
    Ok(file)
}

fn absent(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(info) => {
            reject_link(&info)?;
            ensure!(info.is_file(), "Existing object is not a regular file");
            Ok(false)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

#[cfg(windows)]
pub(crate) fn within(path: &Path, root: &Path) -> bool {
    let mut parts = path.components();
    root.components().all(|root_part| {
        parts.next().is_some_and(|part| {
            // Both paths have already been canonicalized. Also reject case
            // aliases conservatively, including on case-sensitive directories.
            part.as_os_str().to_string_lossy().to_uppercase()
                == root_part.as_os_str().to_string_lossy().to_uppercase()
        })
    })
}

#[cfg(not(windows))]
pub(crate) fn within(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

pub(crate) fn disjoint(a: &Path, b: &Path) -> Result<()> {
    ensure!(
        !within(a, b) && !within(b, a),
        "Store, cache and descriptions must be disjoint"
    );
    Ok(())
}

struct Pending(PathBuf);

pub(crate) fn pending_path(root: &Path) -> Result<PathBuf> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let unique = NONCE.fetch_add(1, Ordering::Relaxed);
    Ok(root.join(format!(".pending-{}-{time}-{unique}", std::process::id())))
}

#[cfg(feature = "release")]
pub(crate) fn scratch(root: &Path) -> Result<File> {
    let path = pending_path(root)?;
    let mut options = File::options();
    options.create_new(true).write(true).read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }
    let file = options.open(&path)?;
    #[cfg(not(windows))]
    fs::remove_file(path)?;
    Ok(file)
}

fn stage(root: &Path) -> Result<(Pending, File)> {
    let path = pending_path(root)?;
    let file = File::create_new(&path)?;
    Ok((Pending(path), file))
}

/// Publish a fully checked staging file without replacing a previous release.
pub(crate) fn publish_pack<T>(
    store: &Store,
    path: &Path,
    capture: impl FnOnce(&mut File) -> Result<(blake3::Hash, T)>,
) -> Result<T> {
    let root = directory(path.parent().context("Expected pack directory")?)?;
    ensure!(
        !within(&root, store.root()),
        "Pack output must be outside the object store"
    );
    publish_new(&root, path, capture)
}

pub(crate) fn new_destination(root: &Path, path: &Path) -> Result<PathBuf> {
    let name = path.file_name().context("Expected output file name")?;
    #[cfg(windows)]
    reject_stream(name)?;
    let destination = root.join(name);
    ensure!(absent(&destination)?, "Output already exists");
    Ok(destination)
}

pub(crate) fn publish_new<T>(
    root: &Path,
    path: &Path,
    capture: impl FnOnce(&mut File) -> Result<(blake3::Hash, T)>,
) -> Result<T> {
    let destination = new_destination(root, path)?;
    #[cfg(unix)]
    let directory = File::open(root)?;
    let (pending, mut file) = stage(root)?;
    let (pin, result) = capture(&mut file)?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(&pending.0, &destination).context("Publish new file")?;
    let cleanup = pending.remove();
    #[cfg(unix)]
    directory.sync_all().with_context(|| {
        format!(
            "Published output with digest {pin}, but directory sync failed. Check it before reuse"
        )
    })?;
    cleanup.with_context(|| {
        format!("Published output with digest {pin}, but staging file removal failed")
    })?;
    Ok(result)
}

impl Pending {
    fn remove(mut self) -> std::io::Result<()> {
        fs::remove_file(std::mem::take(&mut self.0))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Published,
    Existing,
}

#[derive(Debug)]
pub struct Store(PathBuf);

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self(directory(path)?))
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn register(&self, input: &Path) -> Result<(Identity, Status)> {
        let parent = input.parent().context("Input must name a file")?;
        let name = input.file_name().context("Input must name a file")?;
        let canonical_parent = directory(parent)?;
        let source = regular(&canonical_parent.join(name))?;
        self.publish(|staged| scan(source, None, |_, block| Ok(staged.write_all(block)?)))
    }

    pub fn verify(&self, expected: &Identity) -> Result<()> {
        let data = self.object(expected)?;
        scan(data, Some(expected), |_, _| Ok(()))?;
        Ok(())
    }

    pub fn verified_range(
        &self,
        expected: &Identity,
        start: u64,
        length: usize,
    ) -> Result<Vec<u8>> {
        let end = start
            .checked_add(u64::try_from(length)?)
            .context("Range overflow")?;
        ensure!(
            length <= MAX_RANGE && end <= expected.bytes(),
            "Range out of bounds"
        );
        let file = self.object(expected)?;
        let mut range = Vec::with_capacity(length);
        scan(file, Some(expected), |offset, data| {
            let a = start.max(offset);
            let b = end.min(offset + data.len() as u64);
            if a < b {
                range.extend_from_slice(&data[(a - offset) as usize..(b - offset) as usize]);
            }
            Ok(())
        })?;
        ensure!(range.len() == length, "Incomplete verified range");
        Ok(range)
    }

    pub fn cache(&self, cache: &Self, expected: &Identity) -> Result<(Status, u64)> {
        disjoint(self.root(), cache.root())?;
        if cache.verified_hit(expected)? {
            return Ok((Status::Existing, 0));
        }
        let source = self.object(expected)?;
        cache
            .publish(|staged| {
                scan(source, Some(expected), |_, block| {
                    Ok(staged.write_all(block)?)
                })
            })
            .map(|(_, status)| (status, expected.bytes()))
    }

    pub(crate) fn verified_hit(&self, expected: &Identity) -> Result<bool> {
        expected.validate()?;
        if absent(&self.path(expected))? {
            return Ok(false);
        }
        self.verify(expected)?;
        Ok(true)
    }

    pub(crate) fn object(&self, expected: &Identity) -> Result<File> {
        expected.validate()?;
        let file = regular(&self.path(expected))
            .with_context(|| format!("Open object {}", expected.digest()))?;
        ensure!(
            file.metadata()?.len() == expected.bytes(),
            "Object length differs for {}",
            expected.digest()
        );
        Ok(file)
    }

    fn path(&self, identity: &Identity) -> PathBuf {
        self.0.join(identity.digest())
    }

    /// Capture returns the checked identity of exactly what it wrote to the staging file.
    pub(crate) fn publish(
        &self,
        capture: impl FnOnce(&mut File) -> Result<Identity>,
    ) -> Result<(Identity, Status)> {
        let (pending, mut staged) = stage(&self.0)?;
        let id = capture(&mut staged)?;
        staged.sync_all()?;
        drop(staged);
        let destination = self.path(&id);
        let status = match fs::hard_link(&pending.0, &destination) {
            Ok(()) => Status::Published,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Status::Existing,
            Err(e) => return Err(e).with_context(|| format!("Publish object {}", id.digest())),
        };
        #[cfg(unix)]
        if status == Status::Published {
            File::open(&self.0)?.sync_all()?;
        }
        self.verify(&id)?;
        Ok((id, status))
    }
}

pub(crate) fn scan(
    mut input: File,
    expected: Option<&Identity>,
    mut use_block: impl FnMut(u64, &[u8]) -> Result<()>,
) -> Result<Identity> {
    let announced = input.metadata()?.len();
    ensure!(announced <= MAX_PAYLOAD, "Payload size limit exceeded");
    if let Some(expected) = expected {
        ensure!(
            announced == expected.bytes(),
            "Object length differs for {}: expected {}, found {announced}",
            expected.digest(),
            expected.bytes()
        );
    }
    let mut total = 0;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; BUFFER];
    loop {
        // Probe one byte past the announced end to catch growth without
        // consuming or staging an arbitrarily long extension.
        let limit = (announced - total + 1).min(BUFFER as u64) as usize;
        let n = input.read(&mut buffer[..limit])?;
        if n == 0 {
            break;
        }
        let next = total + n as u64;
        ensure!(next <= announced, "Payload grew during read");
        let data = &buffer[..n];
        hasher.update(data);
        use_block(total, data)?;
        total = next;
    }
    ensure!(total == announced, "Payload truncated during read");
    let identity = Identity::new(hasher.finalize().to_hex().to_string(), total)?;
    if let Some(expected) = expected {
        ensure!(
            identity == *expected,
            "Object identity mismatch for {}",
            expected.digest()
        );
    }
    Ok(identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_changing_inputs_do_not_reach_the_staging_sink() -> Result<()> {
        let n = NONCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(".scan-{}-{n}", std::process::id()));
        let writer = File::create_new(&path)?;
        let pending = Pending(path);
        let mut writer = writer;
        writer.write_all(b"bytes")?;

        let wrong = Identity::new("a".repeat(64), 4)?;
        let error = scan(File::open(&pending.0)?, Some(&wrong), |_, _| {
            anyhow::bail!("Called the sink before checking the length")
        })
        .unwrap_err();
        assert!(error.to_string().contains("expected 4, found 5"));

        let mut copied = 0;
        let error = scan(File::open(&pending.0)?, None, |_, block| {
            copied += block.len();
            writer.write_all(b"stale extension")?;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("grew"));
        assert_eq!(copied, 5);
        Ok(())
    }
}
