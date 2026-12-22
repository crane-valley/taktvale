//! One bounded file per output and rendering variant, replaced only after a complete write.
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Component, Path, PathBuf, Prefix},
    sync::atomic::{AtomicU64, Ordering},
};

const MAGIC: &[u8; 8] = b"TVPSO001";
const HEADER: usize = MAGIC.len() + 32 + 32;
pub(super) const LIMIT: usize = 16 << 20;

pub(super) struct Entry {
    pub path: PathBuf,
    pub key: blake3::Hash,
}

pub(super) fn local_dir(root: &Path) -> Option<PathBuf> {
    let Component::Prefix(prefix) = root.components().next()? else {
        return None;
    };
    if !root.is_absolute() || !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
        return None;
    }
    Some(root.join("Taktvale").join("PipelineCache").join("FirCreek"))
}

impl Entry {
    pub fn read(&self) -> io::Result<Vec<u8>> {
        if !fs::symlink_metadata(&self.path)?.is_file() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut file = File::open(&self.path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || !(HEADER as u64 + 1..=(HEADER + LIMIT) as u64).contains(&meta.len()) {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut header = [0; HEADER];
        file.read_exact(&mut header)?;
        if &header[..8] != MAGIC || &header[8..40] != self.key.as_bytes() {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; meta.len() as usize - HEADER];
        file.read_exact(&mut bytes)?;
        if file.read(&mut [0])? != 0 || &header[40..] != blake3::hash(&bytes).as_bytes() {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    pub fn publish(&self, payload: &[u8]) -> io::Result<()> {
        if !(1..=LIMIT).contains(&payload.len()) {
            return Err(ErrorKind::InvalidInput.into());
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = self
            .path
            .with_extension(format!("{}-{nonce}.tmp", std::process::id()));
        fs::create_dir_all(self.path.parent().ok_or(ErrorKind::InvalidInput)?)?;
        let file = File::create_new(&temp)?;
        let result = self
            .write(file, payload)
            .and_then(|()| fs::rename(&temp, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }

    fn write(&self, mut file: File, payload: &[u8]) -> io::Result<()> {
        file.write_all(MAGIC)?;
        file.write_all(self.key.as_bytes())?;
        file.write_all(blake3::hash(payload).as_bytes())?;
        file.write_all(payload)?;
        file.sync_all()
    }
}
