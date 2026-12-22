//! Independent mesh blocks for the Fir Creek player and offline packer.
//! The caller verifies stored and decoded identities against its directory.
mod filter;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use zstd_safe::{CCtx, DCtx};

pub const MAX_PAGE: usize = 64 << 20;
pub const STRIDE: usize = 36;
const BLOCK: usize = 65536;
const MAGIC: &[u8; 4] = b"PZT1";
const RAW: u8 = 0;
const INDEX: u8 = 5;
const VERTEX: u8 = 7;

/// Reject impossible lengths before reserving the decoded allocation.
/// Each block needs an offset, a header and at least one payload byte.
pub fn valid_extent(size: usize, stored: usize) -> bool {
    (1..=MAX_PAGE).contains(&size) && stored < size && stored >= 16 + 9 * size.div_ceil(BLOCK)
}

fn number(data: &[u8], at: usize) -> usize {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
}

fn offset(data: &mut [u8], block: usize, value: usize) {
    let at = 12 + 4 * block;
    data[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn zstd(result: zstd_safe::SafeResult) -> Result<usize> {
    result.map_err(|code| anyhow::anyhow!("Zstandard error: {}", zstd_safe::get_error_name(code)))
}

/// One reusable context per worker. No block refers to a previous frame.
pub struct Decoder {
    context: DCtx<'static>,
    scratch: Vec<u8>,
}

impl Decoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            context: DCtx::try_create().context("Cannot create mesh decoder")?,
            scratch: vec![0; BLOCK],
        })
    }

    /// Expand the verified prefix into the complete destination. On error
    /// discard the destination, which can contain partially expanded data.
    pub fn expand(&mut self, page: &mut [u8], stored: usize) -> Result<()> {
        let size = page.len();
        ensure!(valid_extent(size, stored), "Invalid mesh extent");
        let blocks = size.div_ceil(BLOCK);
        let first = 16 + 4 * blocks;
        ensure!(
            &page[..4] == MAGIC
                && number(page, 4) == BLOCK
                && number(page, 8) == size
                && number(page, 12) == first
                && number(page, 12 + 4 * blocks) == stored,
            "Invalid mesh block directory"
        );
        for i in (0..blocks).rev() {
            let start = i * BLOCK;
            let end = (start + BLOCK).min(size);
            let from = number(page, 12 + 4 * i);
            let to = number(page, 16 + 4 * i);
            // Every pending record and the unread index must precede the
            // destination. In particular, check this before changing page.
            ensure!(
                from >= first
                    && to <= stored
                    && to <= end
                    && to.saturating_sub(from) > 4
                    && (i == 0 || from <= start),
                "Invalid mesh block offsets at {i}"
            );
            let len = end - start;
            let kind = page[from];
            let decoded = usize::from(u16::from_le_bytes([page[from + 2], page[from + 3]])) + 1;
            let payload = from + 4..to;
            ensure!(
                page[from + 1] == 0 && decoded == len,
                "Invalid mesh block header at {i}"
            );
            let stride = match kind {
                RAW => {
                    ensure!(payload.len() == len, "Invalid raw block size");
                    page.copy_within(payload, start);
                    continue;
                }
                VERTEX => STRIDE,
                INDEX => 4,
                _ => bail!("Unknown mesh filter {kind}"),
            };
            let frame = &page[payload];
            // RFC 8878 single-segment frames use the declared content
            // size as their window. Skippable and chained frames are invalid.
            ensure!(
                frame.len() < len
                    && frame.len() >= 5
                    && frame.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
                    && frame[4] & 0x23 == 0x20
                    && zstd_safe::get_frame_content_size(frame).ok() == Some(Some(len as u64))
                    && zstd_safe::find_frame_compressed_size(frame) == Ok(frame.len()),
                "Invalid mesh frame at {i}"
            );
            let scratch = &mut self.scratch[..len];
            ensure!(
                zstd(self.context.decompress(scratch, frame))? == len,
                "Short mesh frame at {i}"
            );
            filter::transform::<true>(scratch, &mut page[start..end], stride);
        }
        Ok(())
    }
}

/// Offline encoder. A raw page is always a valid fallback.
pub struct Encoder {
    context: CCtx<'static>,
    filtered: Vec<u8>,
    frame: Vec<u8>,
    page: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            context: CCtx::try_create().context("Cannot create mesh encoder")?,
            filtered: vec![0; BLOCK],
            frame: vec![0; zstd_safe::compress_bound(BLOCK)],
            page: Vec::new(),
        })
    }

    /// Each group stores 36-byte vertices followed by 4-byte indices.
    /// Borrow the encoded bytes until the next call. Return None if packing
    /// would cost space or require a second page at decode time.
    pub fn encode(
        &mut self,
        raw: &[u8],
        groups: impl IntoIterator<Item = (u32, u32)>,
    ) -> Result<Option<&[u8]>> {
        ensure!((1..=MAX_PAGE).contains(&raw.len()), "Invalid mesh size");
        let mut spans = [(0, 0); 16];
        let mut count = 0;
        let mut at = 0;
        for (vertices, indices) in groups {
            ensure!(
                count < spans.len()
                    && (3..=1_500_000).contains(&vertices)
                    && (3..=4_500_000).contains(&indices)
                    && indices.is_multiple_of(3),
                "Invalid mesh draw"
            );
            let end = at + STRIDE * vertices as usize;
            spans[count] = (at, end);
            count += 1;
            at = end + 4 * indices as usize;
            ensure!(at <= raw.len(), "Short mesh");
        }
        ensure!(at == raw.len(), "Unexpected mesh bytes");

        let blocks = raw.len().div_ceil(BLOCK);
        let page = &mut self.page;
        page.clear();
        page.reserve(raw.len());
        page.extend_from_slice(MAGIC);
        page.extend_from_slice(&(BLOCK as u32).to_le_bytes());
        page.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        page.resize(16 + 4 * blocks, 0);
        for (i, block) in raw.chunks(BLOCK).enumerate() {
            let start = i * BLOCK;
            let end = start + block.len();
            let vertex_bytes: usize = spans[..count]
                .iter()
                .map(|&(a, b)| b.min(end).saturating_sub(a.max(start)))
                .sum();
            let (kind, stride) = if vertex_bytes >= block.len().div_ceil(2) {
                (VERTEX, STRIDE)
            } else {
                (INDEX, 4)
            };
            let filtered = &mut self.filtered[..block.len()];
            filter::transform::<false>(block, filtered, stride);
            let written = zstd(self.context.compress(&mut self.frame[..], filtered, 3))?;
            let (kind, payload) = if written < block.len() {
                (kind, &self.frame[..written])
            } else {
                (RAW, block)
            };
            let pos = page.len();
            if pos + 4 + payload.len() > end {
                return Ok(None);
            }
            offset(page, i, pos);
            page.extend_from_slice(&[kind, 0]);
            page.extend_from_slice(&((block.len() - 1) as u16).to_le_bytes());
            page.extend_from_slice(payload);
        }
        let stored = page.len();
        offset(page, blocks, stored);
        Ok((stored < raw.len()).then_some(page))
    }
}
