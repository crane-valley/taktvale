mod catalog;
pub use catalog::addon::{AddonCatalog, AddonId};
pub use catalog::{Catalog, Group, MAX_CATALOG_BYTES, MAX_GROUPS};

#[cfg(feature = "build")]
pub mod publish;
mod stream;
#[cfg(all(test, feature = "build"))]
mod tests;

use super::{Batch, Hash, Pack, Plan, Product, Window, Worker};
use anyhow::{Result, ensure};
use std::io::{Read, Seek};
use stream::Source;

pub fn read_key_pipe(fields: &mut [&mut [u8]]) -> Result<()> {
    use std::io::{self, IsTerminal};

    // Stdin's shared buffer could retain a copy of the key until process exit.
    fn unbuffered() -> io::Result<std::fs::File> {
        #[cfg(unix)]
        {
            use std::os::fd::AsFd;
            Ok(io::stdin().as_fd().try_clone_to_owned()?.into())
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsHandle;
            Ok(io::stdin().as_handle().try_clone_to_owned()?.into())
        }
        #[cfg(not(any(unix, windows)))]
        Err(io::ErrorKind::Unsupported.into())
    }

    let mut input = unbuffered()?;
    ensure!(
        !input.is_terminal(),
        "provide binary keys through a private pipe"
    );
    for field in fields {
        input.read_exact(field)?;
    }
    match input.read_exact(&mut *zeroize::Zeroizing::new([0; 1])) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(()),
        Err(e) => Err(e.into()),
        Ok(()) => anyhow::bail!("unexpected key input length"),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Protection {
    Signed,
    Encrypted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Policy {
    pub game: u64,
    pub target: u32,
    pub revision: u64,
    pub protection: Protection,
    pub publisher: [u8; 32],
    pub mod_publisher: Option<[u8; 32]>,
}

#[derive(Clone, Copy)]
enum Role {
    Base,
    Group { id: u32, addon: Option<AddonId> },
    Mod(Hash),
}

impl Policy {
    pub fn validate(&self) -> Result<()> {
        self.signer(Role::Base).map(drop)
    }

    fn signer(&self, role: Role) -> Result<&[u8; 32]> {
        ensure!(
            self.game != 0 && self.target != 0 && self.revision != 0,
            "invalid release identity"
        );
        ensure!(
            self.publisher != [0; 32] && self.mod_publisher != Some([0; 32]),
            "missing publisher key"
        );
        ensure!(
            self.mod_publisher != Some(self.publisher),
            "use a distinct mod publisher"
        );
        match role {
            Role::Base | Role::Group { .. } => Ok(&self.publisher),
            Role::Mod(_) => self
                .mod_publisher
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("mods disabled")),
        }
    }
}

pub struct Release<R> {
    pack: Pack<Source<R>>,
    policy: Policy,
}

impl<R: Read + Seek> Release<R> {
    pub fn open(reader: R, policy: Policy, key: Option<&[u8; 32]>) -> Result<Self> {
        let (source, pin) = Source::open(reader, policy, Role::Base, key, u64::MAX)?;
        Ok(Self {
            pack: Pack::open(source, pin, policy.target)?,
            policy,
        })
    }

    pub fn base_pin(&self) -> Hash {
        self.pack.base.index.pin
    }

    pub fn is_paged(&self) -> bool {
        self.pack.is_paged()
    }

    pub fn mod_parent(&self) -> Hash {
        self.pack.base.reader.mod_parent(self.base_pin())
    }

    pub fn mod_pin(&self) -> Option<Hash> {
        self.pack.overlay.as_ref().map(|layer| layer.index.pin)
    }

    pub fn mount_mod(&mut self, reader: R, key: Option<&[u8; 32]>, max_bytes: u64) -> Result<()> {
        let (source, pin) = Source::open(
            reader,
            self.policy,
            Role::Mod(self.mod_parent()),
            key,
            max_bytes,
        )?;
        self.pack.mount_mod(source, pin, max_bytes)
    }

    pub fn unmount_mod(&mut self) {
        self.pack.unmount_mod();
    }

    pub fn verify(&mut self) -> Result<()> {
        self.pack.verify()
    }

    pub fn products(&self) -> impl ExactSizeIterator<Item = Product> + '_ {
        self.pack.products()
    }

    pub fn plan(&self, roots: &[u32]) -> Result<Plan> {
        self.pack.plan(roots)
    }

    pub fn load(&mut self, roots: &[u32], budget: usize) -> Result<Batch> {
        self.pack.load(roots, budget)
    }

    pub fn window(&mut self, id: u32, offset: u64, len: usize, budget: usize) -> Result<Window> {
        self.pack.window(id, offset, len, budget)
    }
}

impl<R: Read + Seek + Send + 'static> Release<R> {
    pub fn worker(self, budget: usize) -> Result<Worker> {
        self.pack.worker(budget)
    }
}
