//! Explicit network step. Never follow URLs, relative files or commands from a scene or glTF.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const HOST: &str = "https://dl.polyhaven.org/file/ph-assets/";
const CLIENT: &str =
    "Taktvale/0.1.0 (https://github.com/crane-valley/taktvale; CC0 forest sample preparation)";
const LISTS: [&str; 3] = [
    include_str!("geometry.json"),
    include_str!("materials-a.json"),
    include_str!("materials-b.json"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    file: String,
    path: String,
    bytes: u64,
    sha256: String,
}
fn safe(path: &str) -> bool {
    path.split('/').all(|p| {
        !p.starts_with('.')
            && !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    })
}
fn directory(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_dir(),
        "Expected a local directory {}",
        path.display()
    );
    Ok(())
}
fn regular(path: &Path, bytes: u64) -> Result<File> {
    let m = fs::symlink_metadata(path)?;
    ensure!(
        m.is_file() && m.len() == bytes,
        "Expected a regular file of {bytes} bytes at {}",
        path.display()
    );
    Ok(File::open(path)?)
}
impl Pin {
    fn check(&self, reader: impl Read, mut out: impl Write) -> Result<()> {
        let mut input = reader.take(self.bytes + 1);
        let mut hash = Sha256::new();
        let mut count = 0;
        let mut buf = [0; 65536];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
        }
        out.flush()?;
        ensure!(
            count == self.bytes && format!("{:x}", hash.finalize()) == self.sha256,
            "Source mismatch for {}",
            self.file
        );
        Ok(())
    }
    fn fetch(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Expected an asset directory")?;
        if !dir.try_exists()? {
            fs::create_dir(dir)?;
        }
        directory(dir)?;
        if path.try_exists()? {
            return self.check(regular(path, self.bytes)?, io::sink());
        }
        eprintln!("Poly Haven   {}   {} bytes", self.file, self.bytes);
        let temp = dir.join(format!(".transfer-{}", std::process::id()));
        let file = File::create_new(&temp)?;
        let retrieve = || -> Result<()> {
            let mut child = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" })
                .args([
                    "--disable",
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--proto",
                    "=https",
                    "--connect-timeout",
                    "20",
                    "--max-time",
                    "900",
                    "--max-filesize",
                    &self.bytes.to_string(),
                    "--user-agent",
                    CLIENT,
                    "--",
                    &format!("{HOST}{}", self.path),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .context("Install curl for the fetch step")?;
            let result = self.check(
                child.stdout.take().context("Missing transfer stream")?,
                file,
            );
            if result.is_err() {
                let _ = child.kill();
            }
            let status = child.wait()?;
            ensure!(
                status.success(),
                "Failed to fetch {} from Poly Haven",
                self.file
            );
            result?;
            fs::hard_link(&temp, path)?;
            Ok(())
        };
        let transfer = retrieve();
        fs::remove_file(&temp)?;
        transfer
    }
}

pub struct Sources {
    root: PathBuf,
    pins: BTreeMap<String, Pin>,
}
impl Sources {
    pub fn new(path: &Path) -> Result<Self> {
        let mut pins = BTreeMap::new();
        for raw in LISTS {
            for p in serde_json::from_str::<Vec<Pin>>(raw)? {
                ensure!(
                    safe(&p.path)
                        && safe(&p.file)
                        && p.file.matches('/').count() == 1
                        && (1..=512 << 20).contains(&p.bytes)
                        && p.sha256.len() == 64
                        && p.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                    "Invalid pinned source"
                );
                ensure!(pins.insert(p.file.clone(), p).is_none(), "Duplicate path");
            }
        }
        Ok(Self {
            root: path.to_path_buf(),
            pins,
        })
    }
    pub fn read(&self, id: &str, name: &str) -> Result<Vec<u8>> {
        let key = format!("{id}/{name}");
        let p = self
            .pins
            .get(&key)
            .with_context(|| format!("Unlisted file {key}"))?;
        directory(&self.root)?;
        directory(&self.root.join(id))?;
        let input = regular(&self.root.join(&key), p.bytes)?;
        let mut data = Vec::with_capacity(p.bytes as usize);
        p.check(input, &mut data)?;
        Ok(data)
    }
    pub fn check(&self, fetch: bool) -> Result<()> {
        if fetch && !self.root.try_exists()? {
            fs::create_dir(&self.root)?;
        }
        directory(&self.root)?;
        for p in self.pins.values() {
            let path = self.root.join(&p.file);
            if fetch {
                p.fetch(&path)?;
            } else {
                directory(path.parent().unwrap())?;
                p.check(regular(&path, p.bytes)?, io::sink())?;
            }
        }
        Ok(())
    }
    pub fn inventory(&self) -> serde_json::Value {
        let mut assets = BTreeMap::<&str, u64>::new();
        for p in self.pins.values() {
            *assets.entry(p.file.split('/').next().unwrap()).or_default() += p.bytes;
        }
        serde_json::json!({"origin":"Poly Haven","license":"CC0-1.0","url":"https://polyhaven.com/license",
            "base":HOST,"files":self.pins.len(),"bytes":assets.values().sum::<u64>(),"assets":assets})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_are_fixed_and_distinct_even_on_windows() {
        let list = Sources::new(Path::new(".")).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for key in list.pins.keys() {
            assert!(seen.insert(key.to_ascii_lowercase()));
        }
        let v = list.inventory();
        assert_eq!(v["assets"].as_object().unwrap().len(), 27);
        assert_eq!(v["files"], 144);
        assert_eq!(v["bytes"], 1483100790);
        for p in [
            "a/../b",
            "/x",
            "A:/x",
            "https://host",
            "a/b?c",
            "a//b",
            "a\\b",
            "file#1",
        ] {
            assert!(!safe(p));
        }
    }
    #[test]
    fn reject_modified_or_partial_bytes_before_use() {
        let p = Pin {
            file: "sample".into(),
            path: "".into(),
            bytes: 3,
            sha256: format!("{:x}", Sha256::digest(b"ABC")),
        };
        for bad in ["AB", "ABC!", "ABD"] {
            assert!(p.check(bad.as_bytes(), io::sink()).is_err());
        }
        let mut bytes = vec![];
        p.check("ABC".as_bytes(), &mut bytes).unwrap();
        assert_eq!(bytes, b"ABC");
    }
}
