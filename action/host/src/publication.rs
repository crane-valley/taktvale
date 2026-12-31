#[cfg(any(test, feature = "faults"))]
pub mod faults;
#[cfg(not(any(test, feature = "faults")))]
pub mod faults {
    use std::io;

    pub fn point(_: &str, _: &str) -> io::Result<()> {
        Ok(())
    }

    pub fn partial(_: &str, _: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        Ok(())
    }
}

use crate::invalid;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub struct Files {
    reader: Reader,
}

pub struct Reader {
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
            "Expected a regular world file",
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
pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    regular(path)?;
    let mut bytes = vec![];
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid("World file too large"));
    }
    Ok(bytes)
}
fn verify(path: &Path, expected: &[u8]) -> io::Result<()> {
    if read(path, expected.len() as u64)? != expected {
        return Err(invalid("World readback mismatch"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}
#[cfg(windows)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    // Windows flushes a directory only through a handle with write access.
    OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)?
        .sync_all()
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn sync_parent(path: &Path) -> io::Result<()> {
    sync_dir(parent(path))
}
pub fn export(root: &Files, path: &Path, bytes: &[u8]) -> io::Result<()> {
    if parent(path).canonicalize()? == root.reader.root {
        return Err(invalid("Export outside the world directory"));
    }
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    verify(path, bytes)?;
    sync_parent(path)
}

pub fn directory(root: &Path) -> io::Result<PathBuf> {
    let meta = fs::symlink_metadata(root)?;
    if !meta.is_dir() || linked(&meta) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Expected a private world directory",
        ));
    }
    root.canonicalize()
}

impl Reader {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn shared(root: &Path) -> io::Result<Self> {
        let root = directory(root)?;
        let path = root.join("writer.lock");
        regular(&path)?;
        let lock = File::open(path)?;
        lock.try_lock_shared()?;
        Ok(Self { root, lock })
    }

    pub fn read(&self, name: &str, limit: u64) -> io::Result<Vec<u8>> {
        read(&self.root.join(name), limit)
    }

    pub fn open_exact(&self, name: &str, length: u64) -> io::Result<File> {
        let path = self.root.join(name);
        regular(&path)?;
        let file = File::open(path)?;
        if file.metadata()?.len() != length {
            return Err(invalid("Unexpected world file length"));
        }
        Ok(file)
    }
}

impl Files {
    pub fn outside(&self, path: &Path) -> io::Result<()> {
        if parent(path).canonicalize()?.starts_with(&self.reader.root) {
            return Err(invalid("Choose a destination outside the source world"));
        }
        Ok(())
    }
    pub fn acquire(root: &Path, new: bool) -> io::Result<Self> {
        if new {
            fs::create_dir(root)?;
            sync_parent(root)?;
        }
        let root = directory(root)?;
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
        Ok(Self {
            reader: Reader { root, lock },
        })
    }
    pub fn reader(&self) -> &Reader {
        &self.reader
    }
    pub fn read(&self, name: &str, limit: u64) -> io::Result<Vec<u8>> {
        self.reader.read(name, limit)
    }
    pub fn replace_open(&self, name: &str, bytes: &[u8]) -> io::Result<File> {
        self.publish(name, bytes)?;
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(self.reader.root.join(name))
    }
    pub fn publish(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.reader.root.join(name);
        let temp = self.reader.root.join("staging.tmp");
        exists(&path)?;
        if exists(&temp)? {
            fs::remove_file(&temp)?;
        }
        let mut f = File::create_new(&temp)?;
        #[cfg(any(test, feature = "faults"))]
        {
            f.write_all(&bytes[..bytes.len() / 2])?;
            faults::point(name, "partial")?;
            f.write_all(&bytes[bytes.len() / 2..])?;
        }
        #[cfg(not(any(test, feature = "faults")))]
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        faults::point(name, "flushed")?;
        verify(&temp, bytes)?;
        faults::point(name, "verified")?;
        fs::rename(temp, path)?;
        faults::point(name, "replaced")?;
        sync_dir(&self.reader.root)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}
