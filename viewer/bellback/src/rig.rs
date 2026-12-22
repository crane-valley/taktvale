use crate::{mesh::Mesh, wind::Volume};
use anyhow::Result;

#[path = "../../src/expedition/rig/core.rs"]
mod core;
pub use core::{Batch, Book, Draw, SOURCE};

impl Book {
    /// Articulate only character vertices. The scene mesh uses its own buffer.
    pub fn batch(&self, mesh: &Mesh, air: &Volume) -> Result<Batch> {
        Batch::build(&self.ranges, mesh, air, 0)
    }

    /// Packed index word and index count for each character part.
    pub fn spans(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.ranges.values().copied()
    }
}
