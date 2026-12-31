use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

pub struct Sources {
    pub files: Vec<String>,
    pub folders: Vec<String>,
}

/// Every file below `inputs`, without tests and without the paths in `except`.
pub fn find(repo: &Path, inputs: &[&str], except: &[String]) -> io::Result<Sources> {
    let mut found = Sources {
        files: vec![],
        folders: vec![],
    };
    for &name in inputs {
        visit(repo, name.to_owned(), except, &mut found)?;
    }
    found.files.sort_unstable();
    Ok(found)
}

fn visit(repo: &Path, name: String, except: &[String], found: &mut Sources) -> io::Result<()> {
    let invalid = |why| io::Error::new(io::ErrorKind::InvalidData, format!("{why}: {name}"));
    let path = repo.join(&name);
    let kind = fs::symlink_metadata(&path)
        .map_err(|e| io::Error::new(e.kind(), format!("{e}: {name}")))?
        .file_type();
    if kind.is_file() {
        found.files.push(name);
    } else if kind.is_dir() {
        for entry in fs::read_dir(&path)? {
            let entry = entry?.file_name();
            let entry = entry.to_str().ok_or_else(|| invalid("Non-UTF-8 name in"))?;
            let path = format!("{name}/{entry}");
            if !matches!(entry, "tests" | "tests.rs") && !except.contains(&path) {
                visit(repo, path, except, found)?;
            }
        }
        found.folders.push(name);
    } else {
        return Err(invalid("Link or special file"));
    }
    Ok(())
}

pub fn digest(repo: &Path, files: &[String]) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    for name in files {
        let data = fs::read(repo.join(name))?;
        for part in [name.as_bytes(), &data] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
    }
    Ok(hash.finalize().into())
}
