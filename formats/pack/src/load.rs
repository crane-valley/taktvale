use super::{MAX_PRODUCTS, PAGE, Pack, Product, aligned};
use anyhow::{Context, Result, ensure};
use std::io::{Read, Seek, SeekFrom};

struct Item {
    product: Product,
    start: usize,
}

struct Run {
    overlay: bool,
    offset: u64,
    start: usize,
}

/// An inspection snapshot. Loading replans against the currently mounted data.
pub struct Plan {
    items: Vec<Item>,
    runs: Vec<Run>,
    bytes: usize,
}

impl Plan {
    pub fn products(&self) -> impl ExactSizeIterator<Item = Product> + '_ {
        self.items.iter().map(|item| item.product)
    }

    /// Bytes requested from both readers, including alignment between neighbors.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn reads(&self) -> usize {
        self.runs.len()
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
    start: usize,
    len: usize,
}

impl Window {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[self.start..self.start + self.len]
    }

    pub fn read_bytes(&self) -> usize {
        self.bytes.len()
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
        };
        let mut previous = None;
        for (i, needed) in active.into_iter().enumerate() {
            if !needed {
                continue;
            }
            let (entry, overlay) = self.entry(i);
            let product = entry.product;
            if let Some((same, end)) = previous
                && same == overlay
                && aligned(end) == entry.offset
            {
                plan.bytes = plan
                    .bytes
                    .checked_add((entry.offset - end) as usize)
                    .context("staging size overflow")?;
            } else {
                plan.runs.push(Run {
                    overlay,
                    offset: entry.offset,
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
                .checked_add(usize::try_from(product.bytes)?)
                .context("staging size overflow")?;
        }
        Ok(plan)
    }

    /// Read each adjacent run into a single bounded buffer. No partial batch escapes.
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
            layer.reader.seek(SeekFrom::Start(run.offset))?;
            layer.reader.read_exact(&mut bytes[run.start..end])?;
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
        let (reader, entry) = if let Some(layer) = &mut self.overlay
            && let Some(&i) = layer.index.slots.get(&id)
        {
            (&mut layer.reader, &layer.index.entries[i])
        } else {
            (&mut self.base.reader, &self.base.index.entries[base])
        };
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
        reader.seek(SeekFrom::Start(entry.offset + start))?;
        reader.read_exact(&mut bytes)?;
        for (i, page) in bytes.chunks(PAGE).enumerate() {
            entry.check_page((start / PAGE as u64) as usize + i, page)?;
        }
        Ok(Window {
            bytes,
            start: (offset - start) as usize,
            len,
        })
    }
}
