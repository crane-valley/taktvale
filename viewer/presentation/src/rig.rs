use crate::{mesh::Mesh, wind::Volume};
use anyhow::Result;

mod core;
pub use core::{Batch, Book, Draw};

impl Draw {
    pub fn place(&mut self, at: crate::math::V, basis: [crate::math::V; 3]) {
        self.at = at;
        self.basis = basis;
    }

    pub fn flex_offset(&self) -> crate::math::V {
        self.bend
    }

    pub fn fold(&mut self) {
        self.floor = Some(0.003);
    }

    pub fn drape(&mut self, bend: crate::math::V) {
        self.floor = Some(0.009);
        self.bend = bend;
    }
}

/// The packed rig of the travelling characters.
pub const WARDEN: &[u8] = include_bytes!("../art/warden.tvr");

impl Book {
    /// Start with only the rig used by the travelling characters.
    pub fn travellers() -> Result<Self> {
        let mut book = Self::default();
        book.add(WARDEN)?;
        Ok(book)
    }

    /// Articulate only character vertices. The scene mesh uses its own buffer.
    pub fn batch(&self, mesh: &Mesh, air: &Volume) -> Result<Batch> {
        Batch::build(&self.ranges, mesh, air, 0)
    }

    /// Packed index word and index count for each character part.
    pub fn spans(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.ranges.values().copied()
    }
}
