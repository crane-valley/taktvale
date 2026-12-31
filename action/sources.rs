use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

const INPUTS: [&str; 25] = [
    "action/Cargo.lock",
    "action/Cargo.toml",
    "action/build.rs",
    "action/compare.schema.json",
    "action/content",
    "action/expedition/Cargo.toml",
    "action/expedition/build.rs",
    "action/expedition/content",
    "action/expedition/src",
    "action/host/Cargo.toml",
    "action/host/src",
    "action/replay/Cargo.toml",
    "action/replay/src",
    "action/scenario.schema.json",
    "action/settlement/Cargo.toml",
    "action/settlement/build.rs",
    "action/settlement/content",
    "action/settlement/src",
    "action/sources.rs",
    "action/space/Cargo.toml",
    "action/space/content",
    "action/space/src",
    "action/src",
    "physics/compound/Cargo.toml",
    "physics/compound/src",
];

pub struct Sources {
    pub files: Vec<String>,
    pub folders: Vec<String>,
}

pub fn find(repo: &Path) -> io::Result<Sources> {
    let mut found = Sources {
        files: vec![],
        folders: vec![],
    };
    for name in INPUTS {
        visit(repo, name.to_owned(), &mut found)?;
    }
    found.files.sort_unstable();
    Ok(found)
}

fn visit(repo: &Path, name: String, found: &mut Sources) -> io::Result<()> {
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
            if !matches!(entry, "tests" | "tests.rs") {
                visit(repo, format!("{name}/{entry}"), found)?;
            }
        }
        found.folders.push(name);
    } else {
        return Err(invalid("Link or special file"));
    }
    Ok(())
}

pub fn digest(repo: &Path, files: &[String]) -> io::Result<String> {
    let mut hash = Sha256::new();
    for name in files {
        let data = fs::read(repo.join(name))?;
        for part in [name.as_bytes(), &data] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
