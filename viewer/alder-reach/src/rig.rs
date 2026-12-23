use crate::{mesh::Mesh, wind::Volume};
use anyhow::Result;
use sha2::{Digest, Sha256};
#[path = "../../src/expedition/rig/core.rs"]
#[allow(
    dead_code,
    reason = "Shared rig parsing also supports battle models and WGSL"
)]
mod core;
pub use core::{Batch, Book, Draw};

pub fn identity() -> serde_json::Value {
    serde_json::json!({"warden":format!("{:x}",Sha256::digest(core::WARDEN))})
}

pub fn load() -> Result<Book> {
    let mut book = Book::default();
    book.add(core::WARDEN)?;
    Ok(book)
}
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
