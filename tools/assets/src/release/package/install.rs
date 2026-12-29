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
    release::{AddonCatalog, Catalog, Group, MAX_CATALOG_BYTES, Policy, Release},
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

pub(super) trait Manifest {
    fn executable(&self) -> Option<Hash>;
    fn notices(&self) -> Hash;
    fn groups(&self) -> &[Group];
    fn group(&self, id: u32) -> Option<Group>;
    fn revision(&self) -> u64;
    fn directory_name(&self) -> String;
    fn open_group<R: Read + Seek>(
        &self,
        id: u32,
        file: R,
        key: Option<&[u8; 32]>,
    ) -> Result<Release<R>>;
}

impl Manifest for Catalog {
    fn revision(&self) -> u64 {
        self.revision()
    }
    fn group(&self, id: u32) -> Option<Group> {
        self.group(id)
    }
    fn directory_name(&self) -> String {
        "Taktvale".to_owned()
    }
    fn executable(&self) -> Option<Hash> {
        Some(self.player())
    }
    fn notices(&self) -> Hash {
        self.notices()
    }
    fn groups(&self) -> &[Group] {
        self.groups()
    }
    fn open_group<R: Read + Seek>(
        &self,
        id: u32,
        file: R,
        key: Option<&[u8; 32]>,
    ) -> Result<Release<R>> {
        self.open_group(id, file, key)
    }
}

impl Manifest for AddonCatalog {
    fn revision(&self) -> u64 {
        self.revision()
    }
    fn group(&self, id: u32) -> Option<Group> {
        self.group(id)
    }
    fn directory_name(&self) -> String {
        self.id().directory_name()
    }
    fn executable(&self) -> Option<Hash> {
        None
    }
    fn notices(&self) -> Hash {
        self.notices()
    }
    fn groups(&self) -> &[Group] {
        self.groups()
    }
    fn open_group<R: Read + Seek>(
        &self,
        id: u32,
        file: R,
        key: Option<&[u8; 32]>,
    ) -> Result<Release<R>> {
        self.open_group(id, file, key)
    }
}

pub(super) struct Install<C = Catalog> {
    pub root: PathBuf,
    pub catalog: C,
    files: BTreeMap<String, Part>,
}

pub(super) type Sizes = BTreeMap<String, u64>;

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
    finish_file(dest, false)
}

pub(super) fn inventory<'a>(root: &Path, names: impl Iterator<Item = &'a String>) -> Result<()> {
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
    finish_file(output, executable)
}

pub(super) fn finish_file(output: File, executable: bool) -> Result<()> {
    #[cfg(not(unix))]
    let _ = executable;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        output.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    Ok(output.sync_all()?)
}

impl Install {
    pub fn open(root: &Path, policy: Policy) -> Result<Self> {
        Self::read(root, |bytes| Catalog::open(bytes, policy))
    }
}

impl<C: Manifest> Install<C> {
    pub(super) fn read(root: &Path, decode: impl FnOnce(&[u8]) -> Result<C>) -> Result<Self> {
        let root = store::directory(root)?;
        let bytes = read_bounded(&root.join(INDEX), MAX_CATALOG_BYTES)?;
        let catalog = decode(&bytes)?;
        let mut files = BTreeMap::from([
            (NOTICES.to_owned(), Part::Notices(catalog.notices())),
            (INDEX.to_owned(), Part::Index(hash(&bytes))),
        ]);
        if let Some(pin) = catalog.executable() {
            files.insert(PLAYER.to_owned(), Part::Player(pin));
        }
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
        let metadata = self.verify_metadata()?;
        let groups = self.verify_groups(key)?;
        Ok(metadata.values().chain(groups.values()).sum())
    }

    pub(super) fn verified_index(&self) -> Result<(Hash, u64)> {
        let index = read_bounded(&self.root.join(INDEX), MAX_CATALOG_BYTES)?;
        let pin = hash(&index);
        ensure!(
            self.files.get(INDEX) == Some(&Part::Index(pin)),
            "catalog changed"
        );
        Ok((pin, index.len() as u64))
    }

    pub fn verify_metadata(&self) -> Result<Sizes> {
        inventory(&self.root, self.files.keys())?;
        let (_, index_bytes) = self.verified_index()?;
        let notices = notices(store::regular(&self.root.join(NOTICES))?)?;
        ensure!(hash(&notices) == self.catalog.notices(), "notices mismatch");
        let mut sizes = Sizes::from([
            (INDEX.to_owned(), index_bytes),
            (NOTICES.to_owned(), notices.len() as u64),
        ]);
        if let Some(expected) = self.catalog.executable() {
            let player = store::regular(&self.root.join(PLAYER))?;
            let metadata = player.metadata()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                ensure!(
                    metadata.permissions().mode() & 0o7122 == 0o100,
                    "invalid player permissions"
                );
            }
            player::verify(player, expected)?;
            sizes.insert(PLAYER.to_owned(), metadata.len());
        }
        Ok(sizes)
    }

    pub fn verify_groups(&self, key: Option<&[u8; 32]>) -> Result<Sizes> {
        let mut sizes = Sizes::new();
        for group in self.catalog.groups() {
            let name = group.file_name();
            let file = store::regular(&self.root.join(&name))?;
            let length = file.metadata()?.len();
            self.catalog.open_group(group.id(), file, key)?.verify()?;
            sizes.insert(name, length);
        }
        Ok(sizes)
    }

    pub(super) fn changes<'a>(&'a self, old: &'a Self) -> impl Iterator<Item = &'a String> {
        self.files
            .iter()
            .filter_map(move |(name, part)| (old.files.get(name) != Some(part)).then_some(name))
    }

    pub fn check_update(&self, old: &Self) -> Result<()> {
        inventory(&self.root, self.changes(old))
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

    pub(super) fn rehearse(
        &self,
        root: &Path,
        old: &Self,
        total: u64,
        key: Option<&[u8; 32]>,
        open: impl Fn(&Path) -> Result<Self>,
    ) -> Result<serde_json::Value> {
        let update = root.join("update");
        let (bytes, files) = self.delta(old, &update)?;
        let extracted = root
            .join("install test")
            .join(self.catalog.directory_name());
        fs::create_dir_all(&extracted)?;
        let patch = open(&update)?;
        ensure!(patch.same_files(self), "unexpected update catalog");
        let (_, installed) = patch.apply(old, &extracted, open, key, u64::MAX)?;
        ensure!(installed == total, "reconstructed size mismatch");
        #[cfg(unix)]
        {
            File::open(&update)?.sync_all()?;
            File::open(&extracted)?.sync_all()?;
            File::open(root.join("install test"))?.sync_all()?;
        }
        let removed: Vec<_> = old
            .catalog
            .groups()
            .iter()
            .filter(|g| self.catalog.group(g.id()).is_none())
            .map(Group::id)
            .collect();
        Ok(serde_json::json!({
            "bytes":bytes,"files":files,"removed":removed,"install_verified":true,
            "previous_revision":old.catalog.revision(),"unchanged_bytes":total-bytes
        }))
    }

    /// Reconstruct in an empty directory. Bound every downloaded file
    /// before copying, then verify the installed bytes, including every page.
    pub fn apply(
        &self,
        old: &Self,
        dest: &Path,
        open: impl FnOnce(&Path) -> Result<Self>,
        key: Option<&[u8; 32]>,
        mut remaining: u64,
    ) -> Result<(Self, u64)> {
        self.check_update(old)?;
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
            remaining = remaining
                .checked_sub(size)
                .ok_or_else(|| anyhow::anyhow!("install byte budget exceeded"))?;
            copy(file, &dest.join(name), size, name == PLAYER)?;
        }
        let installed = open(dest)?;
        ensure!(installed.same_files(self), "catalog changed during update");
        let total = installed.verify(key)?;
        Ok((installed, total))
    }
}
