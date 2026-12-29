//! Load cooked data by stable product ID. Supply the target and the expected
//! index digest from a trusted release, independently of the file being read.
//! Validate each product's schema and contents before activating a batch.
#[cfg(any(feature = "build", test))]
pub mod build;
#[cfg(feature = "compression")]
mod codec;
mod index;
mod load;
#[cfg(feature = "protection")]
pub mod release;
#[cfg(test)]
mod tests;
mod worker;

use anyhow::{Result, ensure};
pub use blake3::{Hash, hash};
use index::Layer;
pub use load::{Batch, Plan, Window};
use std::{
    collections::BTreeMap,
    io::{Read, Seek},
};
pub use worker::Worker;

const MAGIC: &[u8; 8] = b"TVPACK01";
const FOOTER: usize = 32;
const ROW: usize = 64;
const MAX_DATA: u64 = 1 << 32;
/// Maximum number of products per pack or root IDs per request.
pub const MAX_PRODUCTS: usize = 4096;
const MAX_DEPS: usize = 64;
/// Independent verification unit within a large product.
pub const PAGE: usize = 65536;

fn at_eof(reader: &mut impl Read) -> std::io::Result<bool> {
    loop {
        match reader.read(&mut [0]) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            result => return result.map(|n| n == 0),
        }
    }
}

fn aligned(n: u64) -> u64 {
    // Called only on offsets bounded by MAX_DATA.
    n.next_multiple_of(64)
}

fn hashes(bytes: u64) -> usize {
    if bytes <= PAGE as u64 {
        0
    } else {
        bytes.div_ceil(PAGE as u64) as usize
    }
}

/// IDs, kinds, schema versions and targets are nonzero, project-owned numbers.
/// A replaceable product is a data leaf. No filename or executable is resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Product {
    pub id: u32,
    pub kind: u32,
    pub version: u32,
    pub bytes: u64,
    pub digest: Hash,
    pub replaceable: bool,
}

impl Product {
    fn check(&self, dependencies: usize) -> Result<()> {
        ensure!(
            self.id != 0 && self.kind != 0 && self.version != 0,
            "invalid product tag"
        );
        ensure!(
            (1..=MAX_DATA).contains(&self.bytes),
            "invalid product length"
        );
        ensure!(dependencies <= MAX_DEPS, "too many dependencies");
        ensure!(
            !self.replaceable || dependencies == 0,
            "only data leaves can be replaced"
        );
        Ok(())
    }
}

struct Entry {
    product: Product,
    offset: u64,
    // Strictly increasing indices into the preceding part of the directory.
    dependencies: Vec<usize>,
    pages: Vec<Hash>,
    #[cfg(feature = "compression")]
    frames: Vec<codec::Frame>,
}

struct Index {
    pin: Hash,
    target: u32,
    entries: Vec<Entry>,
    slots: BTreeMap<u32, usize>,
    index_bytes: usize,
    paged: bool,
}

/// An immutable base graph and at most one explicitly supplied data overlay.
/// Unrequested data is not read or verified by opening the pack.
pub struct Pack<R> {
    base: Layer<R>,
    overlay: Option<Layer<R>>,
}

impl<R: Read + Seek> Pack<R> {
    pub fn open(reader: R, expected: Hash, target: u32) -> Result<Self> {
        Ok(Self {
            base: Layer::open(reader, expected, target, u64::MAX)?,
            overlay: None,
        })
    }

    /// Enable data mods explicitly. The base release alone decides eligibility.
    /// A failed mount leaves the previous selection intact.
    /// The byte limit covers both the stored mod and its equivalent raw pack.
    pub fn mount_mod(&mut self, reader: R, expected: Hash, max_bytes: u64) -> Result<()> {
        let mut layer = Layer::open(reader, expected, self.base.index.target, max_bytes)?;
        for entry in &layer.index.entries {
            let p = &entry.product;
            let original = &self.base.index.entries[self.base.slot(p.id)?].product;
            ensure!(
                original.replaceable && !p.replaceable && entry.dependencies.is_empty(),
                "replacement is not permitted for product {}",
                p.id
            );
            ensure!(
                (p.kind, p.version) == (original.kind, original.version),
                "incompatible replacement for product {}",
                p.id
            );
        }
        // Mods must pass full byte verification before replacing a working layer.
        layer.verify()?;
        self.overlay = Some(layer);
        Ok(())
    }

    pub fn unmount_mod(&mut self) {
        self.overlay = None;
    }

    /// Check every stored byte, including shadowed base products and padding.
    pub fn verify(&mut self) -> Result<()> {
        self.base.verify()?;
        if let Some(layer) = &mut self.overlay {
            layer.verify()?;
        }
        Ok(())
    }

    /// Bytes in the authenticated base directory, including the footer.
    pub fn index_bytes(&self) -> usize {
        self.base.index.index_bytes
    }

    /// Whether the base uses independent, optionally compressed page records.
    pub fn is_paged(&self) -> bool {
        self.base.index.paged
    }

    /// Effective products in dependency order.
    pub fn products(&self) -> impl ExactSizeIterator<Item = Product> + '_ {
        self.base
            .index
            .entries
            .iter()
            .enumerate()
            .map(|(i, _)| self.entry(i).0.product)
    }

    fn entry(&self, slot: usize) -> (&Entry, bool) {
        let base = &self.base.index.entries[slot];
        if let Some(layer) = &self.overlay
            && let Some(&i) = layer.index.slots.get(&base.product.id)
        {
            return (&layer.index.entries[i], true);
        }
        (base, false)
    }
}
