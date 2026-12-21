use super::{codec::Kind, invalid, io};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(super) struct Files {
    root: PathBuf,
    lock: File,
}

#[cfg(windows)]
fn linked(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn linked(meta: &Metadata) -> bool {
    meta.is_symlink()
}

fn regular(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || linked(&meta) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Expected a regular settlement file",
        ));
    }
    Ok(())
}

fn exists(path: &Path) -> io::Result<bool> {
    match regular(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
pub(super) fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    regular(path)?;
    let mut bytes = vec![];
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("Settlement file too large"));
    }
    Ok(bytes)
}
fn verify(path: &Path, expected: &[u8]) -> io::Result<()> {
    if read(path, expected.len() as u64)? != expected {
        return Err(invalid("Settlement readback mismatch"));
    }
    Ok(())
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn sync_parent(path: &Path) -> io::Result<()> {
    sync_dir(parent(path))
}
pub(super) fn export(root: &Files, path: &Path, bytes: &[u8]) -> io::Result<()> {
    if parent(path).canonicalize()? == root.root {
        return Err(invalid("Export outside the settlement directory"));
    }
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    verify(path, bytes)?;
    sync_parent(path)
}

impl Files {
    pub fn acquire(root: &Path, new: bool) -> io::Result<Self> {
        if new {
            fs::create_dir(root)?;
            sync_parent(root)?;
        }
        let meta = fs::symlink_metadata(root)?;
        if !meta.is_dir() || linked(&meta) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Expected a private settlement directory",
            ));
        }
        let root = root.canonicalize()?;
        let path = root.join("writer.lock");
        if !new {
            regular(&path)?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(new)
            .open(path)?;
        lock.try_lock()?;
        Ok(Self { root, lock })
    }
    pub fn get(&self, name: &str, kind: Kind) -> io::Result<Vec<u8>> {
        read(&self.root.join(name), kind.limit())
    }
    pub fn publish(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.root.join(name);
        let temp = self.root.join("staging.tmp");
        exists(&path)?;
        if exists(&temp)? {
            fs::remove_file(&temp)?;
        }
        let mut f = File::create_new(&temp)?;
        #[cfg(test)]
        {
            f.write_all(&bytes[..bytes.len() / 2])?;
            super::tests::point(name, "partial")?;
            f.write_all(&bytes[bytes.len() / 2..])?;
        }
        #[cfg(not(test))]
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        #[cfg(test)]
        super::tests::point(name, "flushed")?;
        verify(&temp, bytes)?;
        #[cfg(test)]
        super::tests::point(name, "verified")?;
        fs::rename(temp, path)?;
        #[cfg(test)]
        super::tests::point(name, "replaced")?;
        sync_dir(&self.root)
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}
