use super::{
    Entry, FOOTER, Hash, Index, MAGIC, MAX_DATA, MAX_DEPS, MAX_PRODUCTS, PAGE, Product, ROW,
    aligned, hashes,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom},
};

pub(super) struct Layer<R> {
    pub reader: R,
    pub index: Index,
    #[cfg(feature = "compression")]
    decoder: Option<super::codec::Decoder>,
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N]> {
    let (value, rest) = bytes.split_first_chunk().context("short directory")?;
    *bytes = rest;
    Ok(*value)
}

fn word(bytes: &mut &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(take(bytes)?))
}

impl<R: Read + Seek> Layer<R> {
    pub fn open(mut reader: R, expected: Hash, target: u32, limit: u64) -> Result<Self> {
        let end = reader.seek(SeekFrom::End(0))?;
        ensure!(end <= limit, "mod exceeds size limit");
        ensure!(end >= FOOTER as u64, "missing pack footer");
        reader.seek(SeekFrom::Start(end - FOOTER as u64))?;
        let mut footer = [0; FOOTER];
        reader.read_exact(&mut footer)?;
        let f = &mut footer.as_slice();
        let (paged, record) = match &take::<8>(f)? {
            MAGIC => (false, 32),
            #[cfg(feature = "compression")]
            super::codec::MAGIC => (true, super::codec::RECORD),
            _ => anyhow::bail!("unsupported pack"),
        };
        ensure!(target != 0 && word(f)? == target, "wrong pack target");
        let count = word(f)? as usize;
        let edges = word(f)? as usize;
        let pages = word(f)? as usize;
        let data = u64::from_le_bytes(take(f)?);
        // Bound the unauthenticated counts before any multiplication or allocation.
        ensure!(
            (1..=MAX_PRODUCTS).contains(&count) && edges <= count * MAX_DEPS,
            "invalid directory size"
        );
        ensure!(
            data <= MAX_DATA && pages <= (MAX_DATA / PAGE as u64) as usize + count,
            "invalid pack size"
        );
        let size = ROW * count + 4 * edges + record * pages;
        ensure!(
            data + size as u64 + FOOTER as u64 == end,
            "pack length mismatch"
        );

        reader.seek(SeekFrom::Start(data))?;
        let mut directory = vec![0; size];
        reader.read_exact(&mut directory)?;
        let digest = blake3::Hasher::new()
            .update(&directory)
            .update(&footer)
            .finalize();
        ensure!(digest == expected, "pack index mismatch");

        let (mut rows, tail) = directory.split_at(ROW * count);
        let (mut links, mut blocks) = tail.split_at(edges * 4);
        let mut entries = Vec::with_capacity(count);
        let mut slots = BTreeMap::new();
        let mut position = 0;
        let mut raw_index = ROW * count + 4 * edges + FOOTER;
        #[cfg(feature = "compression")]
        let mut stored = 0;
        for i in 0..count {
            let id = word(&mut rows)?;
            let kind = word(&mut rows)?;
            let version = word(&mut rows)?;
            let n = u16::from_le_bytes(take(&mut rows)?) as usize;
            let flags = u16::from_le_bytes(take(&mut rows)?);
            ensure!(flags <= 1, "unknown pack flags");
            let offset = u64::from_le_bytes(take(&mut rows)?);
            let bytes = u64::from_le_bytes(take(&mut rows)?);
            let digest = Hash::from_bytes(take(&mut rows)?);
            let product = Product {
                id,
                kind,
                version,
                bytes,
                digest,
                replaceable: flags == 1,
            };
            product.check(n)?;
            ensure!(slots.insert(id, i).is_none(), "duplicate product ID");
            ensure!(
                offset == position && bytes <= MAX_DATA - position,
                "invalid product extent"
            );
            position = aligned(offset + bytes);
            ensure!(paged || position <= data, "invalid raw extent");
            raw_index += hashes(bytes) * 32;
            ensure!(
                position + raw_index as u64 <= limit,
                "expanded pack exceeds size limit"
            );
            let mut dependencies = Vec::with_capacity(n);
            for _ in 0..n {
                let dep = word(&mut links)? as usize;
                ensure!(
                    dep < i && dependencies.last().is_none_or(|&last| last < dep),
                    "invalid dependency order"
                );
                dependencies.push(dep);
            }
            let n = if paged {
                bytes.div_ceil(PAGE as u64) as usize
            } else {
                hashes(bytes)
            };
            ensure!(n <= blocks.len() / record, "short page table");
            let mut pages = Vec::with_capacity(n);
            #[cfg(feature = "compression")]
            let mut frames = Vec::with_capacity(if paged { n } else { 0 });
            for _page in 0..n {
                #[cfg(feature = "compression")]
                if paged {
                    let len = word(&mut blocks)? as usize;
                    let remaining = bytes - _page as u64 * PAGE as u64;
                    ensure!(
                        (1..=PAGE).contains(&len) && len as u64 <= remaining,
                        "invalid stored page length"
                    );
                    let encoded = Hash::from_bytes(take(&mut blocks)?);
                    let decoded = Hash::from_bytes(take(&mut blocks)?);
                    ensure!(
                        len as u64 != remaining.min(PAGE as u64) || encoded == decoded,
                        "inconsistent raw page digest"
                    );
                    frames.push(super::codec::Frame {
                        offset: stored,
                        len,
                        stored: encoded,
                    });
                    stored += len as u64;
                    ensure!(stored <= data, "invalid stored extent");
                    pages.push(decoded);
                    continue;
                }
                pages.push(Hash::from_bytes(take(&mut blocks)?));
            }
            if paged && pages.len() == 1 {
                ensure!(
                    pages[0] == product.digest,
                    "inconsistent single-page digest"
                );
            }
            entries.push(Entry {
                product,
                offset,
                dependencies,
                pages,
                #[cfg(feature = "compression")]
                frames,
            });
        }
        ensure!(
            (paged || position == data) && links.is_empty() && blocks.is_empty(),
            "unused pack data"
        );
        #[cfg(feature = "compression")]
        let decoder = if paged {
            ensure!(
                stored == data && end < position + raw_index as u64,
                "invalid paged pack footprint"
            );
            Some(super::codec::Decoder::new()?)
        } else {
            None
        };
        Ok(Self {
            reader,
            #[cfg(feature = "compression")]
            decoder,
            index: Index {
                pin: expected,
                target,
                entries,
                slots,
                index_bytes: size + FOOTER,
                paged,
            },
        })
    }

    pub fn slot(&self, id: u32) -> Result<usize> {
        self.index
            .slots
            .get(&id)
            .copied()
            .with_context(|| format!("unknown product {id}"))
    }

    pub fn read(&mut self, slot: usize, start: u64, out: &mut [u8]) -> Result<usize> {
        let entry = &self.index.entries[slot];
        #[cfg(feature = "compression")]
        if let Some(decoder) = &mut self.decoder {
            let first = (start / PAGE as u64) as usize;
            ensure!(
                !out.is_empty() && first + out.len().div_ceil(PAGE) <= entry.frames.len(),
                "invalid frame range"
            );
            self.reader
                .seek(SeekFrom::Start(entry.frames[first].offset))?;
            let mut stored = 0;
            for (i, page) in out.chunks_mut(PAGE).enumerate() {
                decoder.read(&mut self.reader, &entry.frames[first + i], page)?;
                entry.check_page(first + i, page)?;
                stored += entry.frames[first + i].len;
            }
            return Ok(stored);
        }
        self.reader.seek(SeekFrom::Start(entry.offset + start))?;
        self.reader.read_exact(out)?;
        Ok(out.len())
    }

    pub fn verify(&mut self) -> Result<()> {
        self.reader.rewind()?;
        let mut buffer = vec![0; PAGE];
        for entry in &self.index.entries {
            let mut remaining = entry.product.bytes;
            let mut hasher = blake3::Hasher::new();
            let mut page = 0;
            while remaining != 0 {
                let bytes = &mut buffer[..remaining.min(PAGE as u64) as usize];
                #[cfg(feature = "compression")]
                if let Some(decoder) = &mut self.decoder {
                    decoder.read(&mut self.reader, &entry.frames[page], bytes)?;
                } else {
                    self.reader.read_exact(bytes)?;
                }
                #[cfg(not(feature = "compression"))]
                self.reader.read_exact(bytes)?;
                if !entry.pages.is_empty() {
                    entry.check_page(page, bytes)?;
                }
                hasher.update(bytes);
                remaining -= bytes.len() as u64;
                page += 1;
            }
            ensure!(
                hasher.finalize() == entry.product.digest,
                "product digest mismatch"
            );
            if !self.index.paged {
                let pad =
                    &mut buffer[..(aligned(entry.product.bytes) - entry.product.bytes) as usize];
                self.reader.read_exact(pad)?;
                ensure!(pad.iter().all(|&n| n == 0), "nonzero product padding");
            }
        }
        let mut index = blake3::Hasher::new();
        let mut rest = self.index.index_bytes;
        while rest != 0 {
            let n = rest.min(PAGE);
            self.reader.read_exact(&mut buffer[..n])?;
            index.update(&buffer[..n]);
            rest -= n;
        }
        ensure!(index.finalize() == self.index.pin, "pack directory changed");
        ensure!(
            super::at_eof(&mut self.reader)?,
            "pack grew during verification"
        );
        Ok(())
    }
}

impl Entry {
    pub fn check_page(&self, page: usize, bytes: &[u8]) -> Result<()> {
        let expected = if self.pages.is_empty() {
            self.product.digest
        } else {
            self.pages[page]
        };
        ensure!(
            blake3::hash(bytes) == expected,
            "product {} page {page} mismatch",
            self.product.id
        );
        Ok(())
    }
}
