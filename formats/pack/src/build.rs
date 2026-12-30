//! Offline layout and streaming writer. Discard the staging output on error.
use super::{Hash, MAGIC, MAX_DATA, MAX_PRODUCTS, PAGE, Product, aligned, hashes};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
};

pub struct Input {
    pub product: Product,
    /// Direct product IDs, in any order. Duplicate dependencies are errors.
    pub dependencies: Vec<u32>,
}

/// Check product sizes and the complete dependency graph before building a player.
/// The writer validates again when materializing the pack.
pub fn validate(inputs: &[Input]) -> Result<()> {
    order(inputs).map(drop)
}

/// Exact raw footprint before sealing. Also an upper bound with optional paging.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Layout {
    products: usize,
    data: u64,
    directory: u64,
}

impl Layout {
    pub fn measure(inputs: &[Input]) -> Result<Self> {
        validate(inputs)?;
        let mut data = 0;
        let mut directory = 0;
        for input in inputs {
            let length = input.product.bytes;
            data += aligned(length);
            directory += (super::ROW + 4 * input.dependencies.len() + 32 * hashes(length)) as u64;
        }
        Ok(Self {
            products: inputs.len(),
            data,
            directory,
        })
    }

    /// Size check for disjoint dependency components. Validate the final
    /// product set again before writing. A layout has no product identities.
    pub fn combined(self, other: Self) -> Option<Self> {
        let products = self.products + other.products;
        let data = self.data + other.data;
        (products <= MAX_PRODUCTS && data <= MAX_DATA).then_some(Self {
            products,
            data,
            directory: self.directory + other.directory,
        })
    }

    pub fn bytes(self) -> u64 {
        self.data + self.directory + super::FOOTER as u64
    }
}

pub(crate) fn order(inputs: &[Input]) -> Result<Vec<usize>> {
    ensure!(
        (1..=MAX_PRODUCTS).contains(&inputs.len()),
        "invalid product count"
    );
    let mut ids = BTreeMap::new();
    let mut data = 0;
    for (i, entry) in inputs.iter().enumerate() {
        let p = entry.product;
        p.check(entry.dependencies.len())?;
        ensure!(ids.insert(p.id, i).is_none(), "duplicate product ID");
        data += aligned(p.bytes);
        ensure!(data <= MAX_DATA, "pack data limit exceeded");
    }

    let mut ready = BTreeSet::new();
    let mut missing = Vec::with_capacity(inputs.len());
    let mut users = vec![Vec::new(); inputs.len()];
    for (i, entry) in inputs.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for &id in &entry.dependencies {
            ensure!(seen.insert(id), "duplicate dependency {id}");
            let &slot = ids
                .get(&id)
                .with_context(|| format!("missing dependency {id}"))?;
            users[slot].push(i);
        }
        missing.push(seen.len());
        if seen.is_empty() {
            ready.insert(entry.product.id);
        }
    }

    let mut sorted = Vec::with_capacity(inputs.len());
    while let Some(id) = ready.pop_first() {
        let i = ids[&id];
        sorted.push(i);
        for &user in &users[i] {
            missing[user] -= 1;
            if missing[user] == 0 {
                ready.insert(inputs[user].product.id);
            }
        }
    }
    ensure!(sorted.len() == inputs.len(), "cyclic product dependencies");
    Ok(sorted)
}

/// Stream into a fresh, empty staging file. The returned index digest must be
/// distributed independently. The source callback must start at byte zero.
pub fn write<R: Read>(
    output: impl Write,
    target: u32,
    inputs: &[Input],
    source: impl FnMut(&Product) -> Result<R>,
) -> Result<Hash> {
    encode(output, target, inputs, source, Encoding::Raw).map(|(pin, _)| pin)
}

/// Try a paged pack in a fresh staging file. Discard the file on error or
/// `None`. In the latter case use `write` for an equal or smaller raw pack.
#[cfg(feature = "compression")]
pub fn try_write_paged<R: Read>(
    output: impl Write,
    target: u32,
    inputs: &[Input],
    source: impl FnMut(&Product) -> Result<R>,
) -> Result<Option<Hash>> {
    let raw = Layout::measure(inputs)?.bytes();
    let mode = Encoding::Paged(super::codec::Encoder::new()?);
    let (pin, size) = encode(output, target, inputs, source, mode)?;
    Ok((size < raw).then_some(pin))
}

enum Encoding {
    Raw,
    #[cfg(feature = "compression")]
    Paged(super::codec::Encoder),
}

fn encode<R: Read>(
    mut output: impl Write,
    target: u32,
    inputs: &[Input],
    mut source: impl FnMut(&Product) -> Result<R>,
    mut mode: Encoding,
) -> Result<(Hash, u64)> {
    ensure!(target != 0, "invalid pack target");
    let sorted = order(inputs)?;
    let mut slots = BTreeMap::new();
    let mut rows = Vec::new();
    let mut links = Vec::new();
    let mut pages = Vec::new();
    let mut offset = 0_u64;
    let mut stored = 0_u64;
    let mut buffer = vec![0; PAGE];
    for (slot, &i) in sorted.iter().enumerate() {
        let entry = &inputs[i];
        let p = entry.product;
        let mut deps: Vec<u32> = entry.dependencies.iter().map(|id| slots[id]).collect();
        deps.sort_unstable();
        for dep in deps {
            links.extend_from_slice(&dep.to_le_bytes());
        }
        slots.insert(p.id, slot as u32);
        rows.extend_from_slice(&p.id.to_le_bytes());
        rows.extend_from_slice(&p.kind.to_le_bytes());
        rows.extend_from_slice(&p.version.to_le_bytes());
        rows.extend_from_slice(&(entry.dependencies.len() as u16).to_le_bytes());
        rows.extend_from_slice(&u16::from(p.replaceable).to_le_bytes());
        rows.extend_from_slice(&offset.to_le_bytes());
        rows.extend_from_slice(&p.bytes.to_le_bytes());
        rows.extend_from_slice(p.digest.as_bytes());

        let mut reader = source(&p)?;
        let mut remaining = p.bytes;
        let mut digest = blake3::Hasher::new();
        while remaining > 0 {
            let block = &mut buffer[..remaining.min(PAGE as u64) as usize];
            reader
                .read_exact(block)
                .with_context(|| format!("read product {}", p.id))?;
            digest.update(block);
            let data: &[u8] = match &mut mode {
                Encoding::Raw => {
                    if hashes(p.bytes) > 0 {
                        pages.extend_from_slice(blake3::hash(block).as_bytes());
                    }
                    block
                }
                #[cfg(feature = "compression")]
                Encoding::Paged(encoder) => encoder.page(block, &mut pages)?,
            };
            output.write_all(data)?;
            stored += data.len() as u64;
            remaining -= block.len() as u64;
        }
        ensure!(super::at_eof(&mut reader)?, "long product {}", p.id);
        ensure!(
            digest.finalize() == p.digest,
            "product {} identity mismatch",
            p.id
        );
        if matches!(mode, Encoding::Raw) {
            let pad = aligned(p.bytes) - p.bytes;
            output.write_all(&[0; 64][..pad as usize])?;
            stored += pad;
        }
        offset += aligned(p.bytes);
    }
    let mut footer = Vec::new();
    let (magic, record) = match mode {
        Encoding::Raw => (MAGIC, 32),
        #[cfg(feature = "compression")]
        Encoding::Paged(_) => (super::codec::MAGIC, super::codec::RECORD),
    };
    footer.extend_from_slice(magic);
    footer.extend_from_slice(&target.to_le_bytes());
    footer.extend_from_slice(&(sorted.len() as u32).to_le_bytes());
    footer.extend_from_slice(&((links.len() / 4) as u32).to_le_bytes());
    footer.extend_from_slice(&((pages.len() / record) as u32).to_le_bytes());
    footer.extend_from_slice(&stored.to_le_bytes());
    let mut index = blake3::Hasher::new();
    for part in [&rows, &links, &pages, &footer] {
        index.update(part);
        output.write_all(part)?;
        stored += part.len() as u64;
    }
    output.flush()?;
    Ok((index.finalize(), stored))
}
