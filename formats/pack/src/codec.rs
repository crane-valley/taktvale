//! Independent records for the authenticated directory of a paged pack.
use super::{Hash, PAGE};
use anyhow::{Context, Result, ensure};
use std::io::Read;

pub const MAGIC: &[u8; 8] = b"TVPACK02";
pub const RECORD: usize = 4 + 32 + 32;

pub struct Frame {
    pub offset: u64,
    pub len: usize,
    pub stored: Hash,
}

pub struct Decoder {
    input: Vec<u8>,
    context: zstd_safe::DCtx<'static>,
}

impl Decoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            input: vec![0; PAGE],
            context: zstd_safe::DCtx::try_create().context("allocate page decoder")?,
        })
    }

    pub fn read(&mut self, reader: &mut impl Read, frame: &Frame, out: &mut [u8]) -> Result<()> {
        ensure!(
            frame.len <= out.len() && out.len() <= PAGE,
            "invalid page extent"
        );
        if frame.len == out.len() {
            // The directory requires equal hashes here. The caller checks
            // the decoded page once for both representations.
            reader.read_exact(out)?;
            return Ok(());
        }
        let data = &mut self.input[..frame.len];
        reader.read_exact(data)?;
        ensure!(blake3::hash(data) == frame.stored, "stored page mismatch");
        // A single segment bounds the decoder window by the declared content
        // size. Disallow dictionaries, skipped frames and trailing bytes.
        ensure!(
            data.len() >= 5
                && data.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
                && data[4] & 0x23 == 0x20
                && zstd_safe::get_frame_content_size(data).ok() == Some(Some(out.len() as u64))
                && zstd_safe::find_frame_compressed_size(data) == Ok(data.len()),
            "invalid compressed page"
        );
        ensure!(
            self.context.decompress(&mut *out, data) == Ok(out.len()),
            "page decompression failed"
        );
        Ok(())
    }
}

#[cfg(any(feature = "build", test))]
pub struct Encoder {
    buffer: Vec<u8>,
    context: zstd_safe::CCtx<'static>,
}

#[cfg(any(feature = "build", test))]
impl Encoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            buffer: vec![0; zstd_safe::compress_bound(PAGE)],
            context: zstd_safe::CCtx::try_create().context("allocate page encoder")?,
        })
    }

    pub fn page<'a>(&'a mut self, block: &'a [u8], records: &mut Vec<u8>) -> Result<&'a [u8]> {
        let n = self
            .context
            .compress(&mut self.buffer[..], block, 1)
            .map_err(|_| anyhow::anyhow!("page compression failed"))?;
        let data = if n < block.len() {
            &self.buffer[..n]
        } else {
            block
        };
        records.extend_from_slice(&(data.len() as u32).to_le_bytes());
        records.extend_from_slice(blake3::hash(data).as_bytes());
        records.extend_from_slice(blake3::hash(block).as_bytes());
        Ok(data)
    }
}
