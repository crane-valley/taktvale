use super::{MAX_PRODUCTS, PAGE, Pack, Product, aligned};
use anyhow::{Context, Result, ensure};
use std::io::{Read, Seek};

struct Item {
    product: Product,
    start: usize,
}

struct Run {
    overlay: bool,
    id: u32,
    start: usize,
}

/// An inspection snapshot. Loading replans against the currently mounted data.
pub struct Plan {
    items: Vec<Item>,
    runs: Vec<Run>,
    bytes: usize,
    reads: usize,
    stored: usize,
}

impl Plan {
    pub fn products(&self) -> impl ExactSizeIterator<Item = Product> + '_ {
        self.items.iter().map(|item| item.product)
    }

    /// Decoded staging bytes, including any alignment between raw neighbors.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Bytes requested from the pack streams, before any outer protection.
    pub fn stored_bytes(&self) -> usize {
        self.stored
    }

    /// One read per adjacent raw run or independent page, before any short reads.
    pub fn reads(&self) -> usize {
        self.reads
    }
}

/// Products in dependency order, made available only after the entire read succeeds.
pub struct Batch {
    plan: Plan,
    bytes: Vec<u8>,
}

impl Batch {
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (Product, &[u8])> + '_ {
        self.plan.items.iter().map(|item| {
            (
                item.product,
                &self.bytes[item.start..item.start + item.product.bytes as usize],
            )
        })
    }
}

/// A verified slice of a single product. This does not validate dependencies
/// or the rest of the product.
pub struct Window {
    bytes: Vec<u8>,
    stored: usize,
    start: usize,
    len: usize,
}

impl Window {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[self.start..self.start + self.len]
    }

    /// Decoded bytes, including the edges of intersecting pages.
    pub fn read_bytes(&self) -> usize {
        self.bytes.len()
    }

    /// Encoded bytes requested before any outer protection.
    pub fn stored_bytes(&self) -> usize {
        self.stored
    }
}

fn buffer(len: usize, budget: usize) -> Result<Vec<u8>> {
    ensure!(len <= budget, "pack read exceeds budget");
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .context("reserve pack staging")?;
    bytes.resize(len, 0);
    Ok(bytes)
}

impl<R: Read + Seek> Pack<R> {
    /// Resolve roots exactly once, without reading payloads. Each dependency
    /// has a lower slot, so one reverse pass suffices for any graph depth.
    pub fn plan(&self, roots: &[u32]) -> Result<Plan> {
        ensure!(
            (1..=MAX_PRODUCTS).contains(&roots.len()),
            "invalid request size"
        );
        let entries = &self.base.index.entries;
        let mut active = vec![false; entries.len()];
        for &id in roots {
            active[self.base.slot(id)?] = true;
        }
        for (i, entry) in entries.iter().enumerate().rev() {
            if active[i] {
                for &dep in &entry.dependencies {
                    active[dep] = true;
                }
            }
        }
        let mut plan = Plan {
            items: Vec::new(),
            runs: Vec::new(),
            bytes: 0,
            reads: 0,
            stored: 0,
        };
        let mut previous = None;
        for (i, needed) in active.into_iter().enumerate() {
            if !needed {
                continue;
            }
            let (entry, overlay) = self.entry(i);
            let product = entry.product;
            let len = usize::try_from(product.bytes)?;
            let (stored, mut reads) = (len, 1);
            #[cfg(feature = "compression")]
            let stored = if entry.frames.is_empty() {
                stored
            } else {
                reads = entry.frames.len();
                previous = None;
                entry.frames.iter().map(|frame| frame.len).sum()
            };
            if let Some((same, end)) = previous
                && same == overlay
                && aligned(end) == entry.offset
            {
                plan.bytes = plan
                    .bytes
                    .checked_add((entry.offset - end) as usize)
                    .context("staging size overflow")?;
                plan.stored += (entry.offset - end) as usize;
                reads = 0;
            } else {
                plan.runs.push(Run {
                    overlay,
                    id: product.id,
                    start: plan.bytes,
                });
            }
            previous = Some((overlay, entry.offset + product.bytes));
            plan.items.push(Item {
                product,
                start: plan.bytes,
            });
            plan.bytes = plan
                .bytes
                .checked_add(len)
                .context("staging size overflow")?;
            plan.reads += reads;
            plan.stored += stored;
        }
        Ok(plan)
    }

    /// Read into a bounded staging buffer. No partial batch escapes.
    pub fn load(&mut self, roots: &[u32], budget: usize) -> Result<Batch> {
        let plan = self.plan(roots)?;
        let mut bytes = buffer(plan.bytes, budget)?;
        for (i, run) in plan.runs.iter().enumerate() {
            let end = plan.runs.get(i + 1).map_or(plan.bytes, |next| next.start);
            let layer = if run.overlay {
                self.overlay.as_mut().context("missing overlay")?
            } else {
                &mut self.base
            };
            layer.read(layer.slot(run.id)?, 0, &mut bytes[run.start..end])?;
        }
        let batch = Batch { plan, bytes };
        for (product, data) in batch.iter() {
            ensure!(
                blake3::hash(data) == product.digest,
                "product {} digest mismatch",
                product.id
            );
        }
        Ok(batch)
    }

    /// Read only the intersecting verification pages. The budget includes
    /// both edges of the window, even when the caller requests one byte.
    pub fn window(&mut self, id: u32, offset: u64, len: usize, budget: usize) -> Result<Window> {
        let base = self.base.slot(id)?;
        let (layer, slot) = if let Some(layer) = &mut self.overlay
            && let Some(&i) = layer.index.slots.get(&id)
        {
            (layer, i)
        } else {
            (&mut self.base, base)
        };
        let entry = &layer.index.entries[slot];
        let end = offset
            .checked_add(u64::try_from(len)?)
            .context("window overflow")?;
        ensure!(
            len > 0 && end <= entry.product.bytes,
            "invalid product window"
        );
        let start = offset / PAGE as u64 * PAGE as u64;
        let stop = end.next_multiple_of(PAGE as u64).min(entry.product.bytes);
        let mut bytes = buffer(usize::try_from(stop - start)?, budget)?;
        let stored = layer.read(slot, start, &mut bytes)?;
        if !layer.index.paged {
            for (i, page) in bytes.chunks(PAGE).enumerate() {
                layer.index.entries[slot].check_page((start / PAGE as u64) as usize + i, page)?;
            }
        }
        Ok(Window {
            bytes,
            stored,
            start: (offset - start) as usize,
            len,
        })
    }
}
