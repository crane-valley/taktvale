//! The signed catalog is the complete allowlist. An update has no independent
//! instructions for the filesystem and never mutates its source installation.
use super::{player, read_bounded, store};
use crate::read_file_bounded;
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};
use taktvale_pack::{
    Hash, hash,
    release::{Catalog, Group, MAX_CATALOG_BYTES, Policy},
};

pub(super) const PLAYER: &str = if cfg!(windows) {
    "player.exe"
} else {
    "player"
};
pub(super) const NOTICES: &str = "NOTICES.txt";
pub(super) const INDEX: &str = "catalog.tvset";
const NOTICE_LIMIT: usize = 16 << 20;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Part {
    Player(Hash),
    Notices(Hash),
    Index(Hash),
    Data(Group),
}

pub(super) struct Install {
    pub root: PathBuf,
    pub catalog: Catalog,
    files: BTreeMap<String, Part>,
}

pub(super) fn notices(file: File) -> Result<Vec<u8>> {
    let data = read_file_bounded(file, NOTICE_LIMIT)?;
    ensure!(
        !std::str::from_utf8(&data)?.trim().is_empty(),
        "empty notices"
    );
    Ok(data)
}

pub(super) fn write(path: &Path, data: &[u8]) -> Result<()> {
    let mut dest = File::create_new(path)?;
    dest.write_all(data)?;
    Ok(dest.sync_all()?)
}

fn inventory<'a>(root: &Path, names: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut expected: BTreeSet<_> = names.map(String::as_str).collect();
    for item in fs::read_dir(root)? {
        ensure!(
            item?
                .file_name()
                .to_str()
                .is_some_and(|s| expected.remove(s)),
            "unexpected package entry"
        );
    }
    ensure!(expected.is_empty(), "missing package files");
    Ok(())
}

pub(super) fn copy(mut source: File, dest: &Path, length: u64, executable: bool) -> Result<()> {
    source.rewind()?;
    let mut output = File::create_new(dest)?;
    ensure!(
        io::copy(&mut source.take(length + 1), &mut output)? == length,
        "source changed during copy"
    );
    #[cfg(not(unix))]
    let _ = executable;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        output.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    Ok(output.sync_all()?)
}

impl Install {
    pub fn open(root: &Path, policy: Policy) -> Result<Self> {
        let root = store::directory(root)?;
        let bytes = read_bounded(&root.join(INDEX), MAX_CATALOG_BYTES)?;
        let catalog = Catalog::open(&bytes, policy)?;
        let mut files = BTreeMap::from([
            (PLAYER.to_owned(), Part::Player(catalog.player())),
            (NOTICES.to_owned(), Part::Notices(catalog.notices())),
            (INDEX.to_owned(), Part::Index(hash(&bytes))),
        ]);
        for group in catalog.groups() {
            files.insert(group.file_name(), Part::Data(*group));
        }
        Ok(Self {
            root,
            catalog,
            files,
        })
    }

    pub fn same_files(&self, other: &Self) -> bool {
        self.files == other.files
    }

    pub fn verify(&self, key: Option<&[u8; 32]>) -> Result<u64> {
        inventory(&self.root, self.files.keys())?;
        let mut total = 0;
        for (name, part) in &self.files {
            let file = store::regular(&self.root.join(name))?;
            let metadata = file.metadata()?;
            total += metadata.len();
            match part {
                Part::Player(pin) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        ensure!(
                            metadata.permissions().mode() & 0o7100 == 0o100,
                            "invalid player permissions"
                        );
                    }
                    player::verify(file, *pin)?;
                }
                Part::Notices(pin) => ensure!(hash(&notices(file)?) == *pin, "notices mismatch"),
                Part::Index(pin) => ensure!(
                    hash(&read_file_bounded(file, MAX_CATALOG_BYTES)?) == *pin,
                    "catalog changed"
                ),
                Part::Data(group) => {
                    self.catalog.open_group(group.id(), file, key)?.verify()?;
                }
            }
        }
        Ok(total)
    }

    fn changes<'a>(&'a self, old: &'a Self) -> impl Iterator<Item = &'a String> {
        self.files
            .iter()
            .filter_map(move |(name, part)| (old.files.get(name) != Some(part)).then_some(name))
    }

    pub fn delta(&self, old: &Self, dest: &Path) -> Result<(u64, Vec<String>)> {
        fs::create_dir(dest)?;
        let mut bytes = 0;
        let mut changed = Vec::new();
        for name in self.changes(old) {
            let file = store::regular(&self.root.join(name))?;
            let size = file.metadata()?.len();
            copy(file, &dest.join(name), size, name == PLAYER)?;
            bytes += size;
            changed.push(name.clone());
        }
        Ok((bytes, changed))
    }

    /// Reconstruct in an empty directory. Bound every downloaded file
    /// before copying, then verify the installed bytes, including every page.
    pub fn apply(
        &self,
        old: &Self,
        dest: &Path,
        policy: Policy,
        key: Option<&[u8; 32]>,
    ) -> Result<u64> {
        inventory(&self.root, self.changes(old))?;
        for (name, part) in &self.files {
            let from = if old.files.get(name) == Some(part) {
                &old.root
            } else {
                &self.root
            };
            let mut file = store::regular(&from.join(name))?;
            let size = file.metadata()?.len();
            match part {
                Part::Index(_) => ensure!(size <= MAX_CATALOG_BYTES as u64, "oversized catalog"),
                Part::Player(_) => ensure!(size <= player::LIMIT as u64, "oversized player"),
                Part::Notices(_) => ensure!(size <= NOTICE_LIMIT as u64, "oversized notices"),
                Part::Data(group) => {
                    // This checks the exact physical length against the signed length
                    // and page tag count before we copy anything from this group.
                    self.catalog.open_group(group.id(), &mut file, key)?;
                }
            }
            copy(file, &dest.join(name), size, name == PLAYER)?;
        }
        let installed = Self::open(dest, policy)?;
        ensure!(installed.same_files(self), "catalog changed during update");
        installed.verify(key)
    }
}
