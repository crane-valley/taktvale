//! Shared primitives for the forest directory and client-side cook.
use anyhow::{Context, Result, ensure};

#[derive(Default)]
pub struct Writer(pub Vec<u8>);
impl Writer {
    pub fn byte(&mut self, value: u8) {
        self.0.push(value);
    }
    pub fn word(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }
    pub fn floats<const N: usize>(&mut self, values: [f32; N]) {
        for v in values {
            self.word(v.to_bits());
        }
    }
    pub fn name(&mut self, key: &str) -> Result<()> {
        ensure!((1..=64).contains(&key.len()), "Invalid forest name length");
        self.byte(key.len() as u8);
        self.0.extend(key.as_bytes());
        Ok(())
    }
    pub fn digest(&mut self, hex: &str) -> Result<()> {
        ensure!(hex.len() == 64 && hex.is_ascii(), "Invalid SHA-256");
        for i in (0..64).step_by(2) {
            self.byte(u8::from_str_radix(&hex[i..i + 2], 16)?);
        }
        Ok(())
    }
}

pub struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (item, rest) = self.0.split_at_checked(n).context("Short forest record")?;
        self.0 = rest;
        Ok(item)
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn count(&mut self, min: u8, max: u8) -> Result<u8> {
        let n = self.byte()?;
        ensure!((min..=max).contains(&n), "Invalid count or flag");
        Ok(n)
    }
    pub fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    pub fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut a = [0.; N];
        for f in &mut a {
            *f = f32::from_bits(self.word()?);
            ensure!(f.is_finite(), "Nonfinite forest value");
        }
        Ok(a)
    }
    pub fn name(&mut self) -> Result<String> {
        let len = self.count(1, 64)?;
        Ok(std::str::from_utf8(self.take(usize::from(len))?)?.to_owned())
    }
    pub fn digest(&mut self) -> Result<String> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(64);
        for &v in self.take(32)? {
            s.push(HEX[usize::from(v >> 4)] as char);
            s.push(HEX[usize::from(v & 15)] as char);
        }
        Ok(s)
    }
    pub fn end(self) -> Result<()> {
        ensure!(self.0.is_empty(), "Trailing forest records");
        Ok(())
    }
}

/// Finish and verify the private sibling before making a new, non-replacing name visible.
pub fn publish<T>(
    path: &std::path::Path,
    write: impl FnOnce(&mut std::fs::File) -> Result<()>,
    verify: impl FnOnce(&std::path::Path) -> Result<T>,
) -> Result<T> {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Pending(PathBuf);
    impl Drop for Pending {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    ensure!(!path.try_exists()?, "Choose a new output file");
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = path.with_file_name(format!(".forest-{}-{id}.tmp", std::process::id()));
    ensure!(name != path, "Choose a different output name");
    let mut file = fs::File::create_new(&name)?;
    let private = Pending(name);
    write(&mut file)?;
    file.sync_all()?;
    drop(file);
    let report = verify(&private.0)?;
    fs::hard_link(&private.0, path)
        .context("Publish a new forest file on a filesystem with hard links")?;
    Ok(report)
}
