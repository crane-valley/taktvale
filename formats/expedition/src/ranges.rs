//! Selective reads for a pinned, fully verified cook. A page proves only its own bytes.
//! Whole-product admission still uses the original complete reader.
mod build;
mod directory;
mod input;

pub use build::build;
pub use directory::Index;
pub use input::{Input, Inputs, Page};

use crate::Result;
use std::io::{Read, Seek, SeekFrom};
use taktvale_action::{camp::store::session, frontier::MAX_TICKS};

pub const FORMAT: &str = "TVSPAN01";
const HEADER: usize = 64;
const ENTRY: usize = 48;
const ROWS: usize = 32;
pub const MAX_INDEX: usize = HEADER + ENTRY * (1 + (MAX_TICKS as usize).div_ceil(ROWS));
pub const MAX_PAGE: usize = ROWS * session::INPUT_BYTES;
const _: () = assert!(MAX_TICKS as usize >= taktvale_action::camp::MAX_ACTIONS);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Dense,
    Runs,
    Plan,
    Game,
}

impl Kind {
    fn stride(self) -> Result<usize> {
        match self {
            Self::Dense => Ok(3),
            Self::Runs => Ok(5),
            Self::Plan => Ok(session::INPUT_BYTES),
            Self::Game => Err("no_inputs"),
        }
    }
}

/// An authenticated descriptor. Only a checked index can construct one.
#[derive(Debug, Clone, Copy)]
pub struct Span {
    product_len: usize,
    offset: usize,
    size: usize,
    digest: blake3::Hash,
}

impl Span {
    pub fn offset(&self) -> usize {
        self.offset
    }
    pub fn size(&self) -> usize {
        self.size
    }
    pub fn digest(&self) -> blake3::Hash {
        self.digest
    }

    fn verify<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8]> {
        if blake3::hash(bytes) != self.digest {
            return Err("range_digest");
        }
        Ok(bytes)
    }

    /// The view cannot outlive or overlap a mutation of its backing slice.
    pub fn view<'a>(&self, product: &'a [u8]) -> Result<&'a [u8]> {
        if product.len() != self.product_len {
            return Err("range_product_size");
        }
        let end = self.offset.checked_add(self.size).ok_or("range_bounds")?;
        self.verify(product.get(self.offset..end).ok_or("range_bounds")?)
    }

    /// Read only this span. On error scratch may contain unverified bytes.
    /// A successful view borrows scratch, so it survives closing the file.
    pub fn read<'a>(
        &self,
        source: &mut (impl Read + Seek),
        scratch: &'a mut [u8],
    ) -> Result<&'a [u8]> {
        let out = scratch.get_mut(..self.size).ok_or("range_scratch")?;
        if source.seek(SeekFrom::End(0)).map_err(|_| "range_seek")? != self.product_len as u64 {
            return Err("range_product_size");
        }
        let offset = self.offset as u64;
        if source
            .seek(SeekFrom::Start(offset))
            .map_err(|_| "range_seek")?
            != offset
        {
            return Err("range_seek");
        }
        source.read_exact(out).map_err(|_| "range_read")?;
        self.verify(out)
    }
}
