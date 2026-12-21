use super::worker::{CAPACITY, Reply, Worker};
use super::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use wgpu::{Buffer, BufferDescriptor, BufferUsages, Device, Queue, RenderPass};

const BLOCK: usize = 256 * TRI;

#[derive(Default)]
struct Stats {
    requests: u64,
    read: u64,
    uploaded: u64,
    peak: usize,
    evictions: u64,
    discarded: u64,
    fallback_frames: u64,
    failures: usize,
    high_water: usize,
    visible_triangles: u32,
    base_shown: u32,
    fine: u32,
    middle: u32,
    culled: u32,
    turns: u64,
}

#[derive(Debug, Default)]
struct Choice {
    visible: bool,
    wants: bool,
    key: Option<usize>,
}

struct SelectionPlan {
    leaves: Vec<Choice>,
    priority: Vec<usize>,
    reserved: BTreeSet<usize>,
}
fn slot_bytes(indexed: bool) -> usize {
    if indexed { indexed::SLOT } else { BLOCK }
}

fn blocks(p: &Page) -> usize {
    p.indexed
        .map_or_else(|| p.resident().div_ceil(BLOCK), |v| v.slots(p.triangles))
}

fn runs(slots: &[usize], bytes: usize, unit: usize, stride: usize) -> Vec<Range<u32>> {
    let mut spans: Vec<Range<u32>> = Vec::new();
    let mut left = bytes;
    for &slot in slots {
        let start = (slot * unit / stride) as u32;
        let len = left.min(unit);
        let end = start + (len / stride) as u32;
        if let Some(last) = spans.last_mut()
            && last.end == start
        {
            last.end = end;
        } else {
            spans.push(start..end);
        }
        left -= len;
    }
    debug_assert_eq!(left, 0);
    spans
}

fn projected(patch: &Patch, lens: Lens, height: u32) -> Option<f32> {
    let v = patch.centre - lens.eye;
    let z = v.dot(lens.forward);
    let r = patch.radius;
    let outside = |t: f32, k: f32| t.abs() > z * k + r * (1. + k * k).sqrt();
    if z + r < Lens::NEAR
        || z - r > Lens::FAR
        || outside(v.dot(lens.right), lens.aspect / lens.focal)
        || outside(v.dot(lens.up), 1. / lens.focal)
    {
        return None;
    }
    Some(height as f32 * lens.focal * 0.5 / (z - r).max(Lens::NEAR))
}

fn select(
    chunks: &[Patch],
    options: Options,
    lens: Lens,
    height: u32,
    failed: &BTreeSet<usize>,
) -> SelectionPlan {
    let mut scores = Vec::new();
    let mut leaves = Vec::with_capacity(chunks.len());
    for (index, patch) in chunks.iter().enumerate() {
        let mut choice = Choice::default();
        if let Some(ppm) = projected(patch, lens, height) {
            choice.visible = true;
            let [base, middle] = patch.error.map(|e| ppm * e);
            if base > options.pixels {
                choice.wants = true;
                let first = index * 2;
                let short = blocks(&patch.pages[0]);
                let full = blocks(&patch.pages[1]);
                let missing = failed.contains(&first);
                let can_refine = middle > options.pixels && !failed.contains(&(first + 1));
                if can_refine && (missing || full <= short) {
                    scores.push((first + 1, base));
                } else if !missing {
                    scores.push((first, base));
                    if can_refine {
                        scores.push((first + 1, middle));
                    }
                }
            }
        }
        leaves.push(choice);
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let indexed = chunks.first().is_some_and(|p| p.pages[0].indexed.is_some());
    let mut available = options.budget / slot_bytes(indexed);
    for &(key, _) in &scores {
        let patch = &chunks[key / 2];
        let prior = leaves[key / 2]
            .key
            .map_or(0, |k| blocks(&patch.pages[k % 2]));
        let size = blocks(&patch.pages[key % 2]);
        if size <= available + prior {
            leaves[key / 2].key = Some(key);
            available = available + prior - size;
        }
    }
    let priority: Vec<_> = scores
        .iter()
        .filter_map(|&(key, _)| (leaves[key / 2].key == Some(key)).then_some(key))
        .collect();
    let reserved = priority.iter().copied().collect();
    SelectionPlan {
        leaves,
        priority,
        reserved,
    }
}

struct Entry {
    used: u64,
    slots: Vec<usize>,
    spans: Vec<Range<u32>>,
}

pub struct Cache {
    chunks: Arc<[Patch]>,
    options: Options,
    worker: Worker,
    waiting: BTreeSet<usize>,
    failed: BTreeSet<usize>,
    stopped: bool,
    arena: Option<Buffer>,
    unit: usize,
    free: BTreeSet<usize>,
    entries: BTreeMap<usize, Entry>,
    draw_root: Vec<Range<u32>>,
    draw_pages: Vec<Range<u32>>,
    root: u32,
    stats: Stats,
    id: String,
    view: String,
}

impl Cache {
    pub fn new(device: &Device, archive: &Archive) -> Result<Self> {
        let chunks: Arc<[Patch]> = archive.chunks.clone().into();
        let worker = Worker::new(archive, chunks.clone())?;
        let unit = slot_bytes(archive.indexed);
        let slots = archive.options.budget / unit;
        let arena = (slots > 0).then(|| {
            device.create_buffer(&BufferDescriptor {
                label: Some("Resident mesh pages"),
                size: (slots * unit) as u64,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST | BufferUsages::INDEX,
                mapped_at_creation: false,
            })
        });
        Ok(Self {
            chunks,
            options: archive.options,
            worker,
            arena,
            unit,
            stopped: false,
            waiting: BTreeSet::new(),
            failed: BTreeSet::new(),
            free: (0..slots).collect(),
            entries: BTreeMap::new(),
            draw_root: Vec::new(),
            draw_pages: Vec::new(),
            root: archive.base * 3,
            stats: Stats::default(),
            id: archive.id.clone(),
            view: String::new(),
        })
    }

    fn used(&self) -> usize {
        (self.options.budget / self.unit - self.free.len()) * self.unit
    }
    pub fn stats(&self) -> Value {
        let t = &self.stats;
        json!({"archive":self.id,"cache_limit":self.options.budget,"allocated":self.options.budget/self.unit*self.unit,"slot_bytes":self.unit,
            "resident":self.used(),"peak_resident":t.peak,"uploads":t.uploaded,"disk_bytes":t.read,
            "requests":t.requests,"evictions":t.evictions,"stale":t.discarded,"errors":t.failures,
            "pending":self.waiting.len(),"max_pending":t.high_water,"reader_stopped":self.stopped,
            "base_fallback_frames":t.fallback_frames,"base_fallbacks":t.base_shown,"fine":t.fine,"middle":t.middle,
            "culled":t.culled,"submitted_triangles":t.visible_triangles,"updates":t.turns,
            "view":self.view,"error_px":self.options.pixels})
    }

    pub fn provenance(&self) -> Value {
        json!({"archive":self.id,"cache_limit":self.options.budget,"error_px":self.options.pixels,"view":self.view})
    }

    fn upload(&mut self, queue: &Queue, key: usize, data: archive::Payload, plan: &SelectionPlan) {
        let need = blocks(&self.chunks[key / 2].pages[key % 2]);
        while self.free.len() < need {
            let candidate = self
                .entries
                .iter()
                .filter(|(k, _)| !plan.reserved.contains(k))
                .min_by_key(|(_, entry)| entry.used)
                .map(|(&k, _)| k);
            let Some(evict) = candidate else { return };
            let old = self.entries.remove(&evict).unwrap();
            self.free.extend(old.slots);
            self.stats.evictions += 1;
        }
        let slots: Vec<_> = (0..need).map(|_| self.free.pop_first().unwrap()).collect();
        let write = |slots: &[usize], bytes: &[u8], stride: usize| {
            let spans = runs(slots, bytes.len(), self.unit, stride);
            let mut offset = 0;
            for span in &spans {
                let count = span.len() * stride;
                queue.write_buffer(
                    self.arena.as_ref().unwrap(),
                    span.start as u64 * stride as u64,
                    &bytes[offset..offset + count],
                );
                offset += count;
            }
            spans
        };
        let spans = match &data {
            archive::Payload::Flat(raw) => write(&slots, raw, VERTEX),
            archive::Payload::Indexed(page) => {
                let bytes = page.vertices.as_flattened();
                let (verts, order) = slots.split_at(bytes.len().div_ceil(self.unit));
                write(verts, bytes, indexed::STRIDE);
                write(order, &page.remap(verts), 4)
            }
        };
        self.entries.insert(
            key,
            Entry {
                used: self.stats.turns,
                slots,
                spans,
            },
        );
        self.stats.peak = self.stats.peak.max(self.used());
        self.stats.uploaded += data.bytes() as u64;
    }

    fn complete(&mut self, queue: &Queue, reply: Reply, plan: &SelectionPlan) -> bool {
        let key = reply.key;
        self.waiting.remove(&key);
        self.stats.read += reply.read;
        match reply.data {
            Err(_) => {
                self.failed.insert(key);
                self.stats.failures += 1;
                return true;
            }
            Ok(data) if plan.reserved.contains(&key) => self.upload(queue, key, data, plan),
            Ok(_) => self.stats.discarded += 1,
        }
        false
    }

    fn request(&mut self, plan: &SelectionPlan) -> Result<()> {
        for &key in &plan.priority {
            if self.waiting.len() == CAPACITY {
                break;
            }
            if self.waiting.contains(&key) || self.entries.contains_key(&key) {
                continue;
            }
            self.worker.request(key)?;
            self.waiting.insert(key);
            self.stats.requests += 1;
            self.stats.high_water = self.stats.high_water.max(self.waiting.len());
        }
        Ok(())
    }

    pub fn prepare(&mut self, queue: &Queue, lens: Lens, height: u32, settle: bool) {
        self.stats.turns += 1;
        let choose = |s: &Self| select(&s.chunks, s.options, lens, height, &s.failed);
        let mut plan = choose(self);
        while !self.stopped {
            let mut retry = false;
            for _ in 0..CAPACITY {
                if self.waiting.is_empty() {
                    break;
                }
                match self.worker.receive(settle) {
                    Ok(Some(reply)) => retry |= self.complete(queue, reply, &plan),
                    Ok(None) => break,
                    Err(_) => {
                        self.stopped = true;
                        self.waiting.clear();
                        break;
                    }
                }
            }
            if retry {
                plan = choose(self);
            }
            if self.stopped {
                break;
            }
            if self.request(&plan).is_err() {
                self.stopped = true;
                self.waiting.clear();
                break;
            }
            if !settle || self.waiting.is_empty() {
                break;
            }
        }
        self.plan_draw(plan);
    }

    fn plan_draw(&mut self, plan: SelectionPlan) {
        self.draw_root.clear();
        self.draw_pages.clear();
        let t = &mut self.stats;
        t.base_shown = 0;
        t.fine = 0;
        t.middle = 0;
        t.culled = 0;
        let mut cursor = 3;
        let mut state = Vec::with_capacity(self.chunks.len());
        for (patch, choice) in self.chunks.iter().zip(plan.leaves) {
            let viable = choice.key.map(|desired| {
                if self.entries.contains_key(&desired) {
                    desired
                } else {
                    desired ^ 1
                }
            });
            let code = if !choice.visible {
                t.culled += 1;
                0
            } else if let Some(key) = viable
                && let Some(entry) = self.entries.get_mut(&key)
            {
                entry.used = t.turns;
                self.draw_pages.extend(entry.spans.iter().cloned());
                if key % 2 == 0 {
                    t.middle += 1;
                    2
                } else {
                    t.fine += 1;
                    3
                }
            } else {
                if choice.wants {
                    t.base_shown += 1;
                }
                1
            };
            state.push(code);
            if code != 1 {
                if cursor < patch.base.start {
                    self.draw_root.push(cursor..patch.base.start);
                }
                cursor = patch.base.end;
            }
        }
        if cursor < self.root {
            self.draw_root.push(cursor..self.root);
        }
        self.view = codec::digest_hex(&codec::hash(&state));
        t.fallback_frames += u64::from(t.base_shown > 0);
        t.visible_triangles = self
            .draw_root
            .iter()
            .chain(&self.draw_pages)
            .map(|r| r.len() as u32 / 3)
            .sum::<u32>();
    }

    pub fn draw(
        &self,
        root: &Buffer,
        pass: &mut RenderPass<'_>,
        indexed: Option<&(wgpu::RenderPipeline, wgpu::BindGroup)>,
    ) {
        pass.set_vertex_buffer(0, root.slice(..));
        for span in &self.draw_root {
            pass.draw(span.clone(), 0..1);
        }
        if let Some(arena) = &self.arena {
            pass.set_vertex_buffer(0, arena.slice(..));
            if let Some((pipeline, group)) = indexed {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.set_index_buffer(arena.slice(..), wgpu::IndexFormat::Uint32);
                for span in &self.draw_pages {
                    pass.draw_indexed(span.clone(), 0, 0..1);
                }
            } else {
                for span in &self.draw_pages {
                    pass.draw(span.clone(), 0..1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(p: V) -> Patch {
        Patch {
            base: 3..6,
            centre: p,
            radius: 0.87,
            error: [0.54, 0.13],
            pages: [256, 1024].map(|triangles| Page {
                offset: 0,
                indexed: None,
                triangles,
                digest: [0; 32],
            }),
        }
    }
    fn lens() -> Lens {
        Lens {
            eye: V::default(),
            right: X,
            up: Y,
            forward: -Z,
            focal: 2.,
            aspect: 1.777,
        }
    }
    #[test]
    fn select_by_screen_error_then_reserve_actual_block_sizes() {
        let p = [
            chunk(-Z * 6.),
            chunk(-Z * 7.),
            chunk(-Z * 172.),
            chunk(Z * 4.),
            chunk(X * 27. - Z * 3.),
        ];
        let plan = |n| {
            select(
                &p,
                Options {
                    budget: n * BLOCK,
                    pixels: 2.,
                },
                lens(),
                720,
                &BTreeSet::new(),
            )
        };
        assert!(plan(0).priority.is_empty());
        assert_eq!(plan(1).priority, [0]);
        assert_eq!(plan(2).priority, [0, 2]);
        assert_eq!(plan(5).reserved, BTreeSet::from([1, 2]));
        assert_eq!(plan(9).reserved, BTreeSet::from([1, 3, 4]));
        assert!(!plan(9).leaves[3].visible && !plan(9).leaves[4].visible);
        assert!(
            select(
                &p,
                Options {
                    budget: 12 * BLOCK,
                    pixels: 100.
                },
                lens(),
                720,
                &BTreeSet::new()
            )
            .priority
            .is_empty()
        );
        let skipped = select(
            &p,
            Options {
                budget: 24 * BLOCK,
                pixels: 2.,
            },
            lens(),
            720,
            &BTreeSet::from([1, 2, 3]),
        );
        assert_eq!(skipped.reserved, BTreeSet::from([0, 4]));
    }
    #[test]
    fn partial_vertex_and_index_runs_preserve_all_triangles() {
        let slot = indexed::SLOT;
        assert_eq!(
            runs(&[1, 2, 5], slot * 2 + 24, slot, indexed::STRIDE),
            [128..384, 640..641]
        );
        assert_eq!(
            runs(&[0, 4, 5], slot * 2 + 12, slot, 4),
            [0..768, 3072..3843]
        );
        let mut p = chunk(-Z * 7.);
        for (page, n) in p.pages.iter_mut().zip([128, 256]) {
            page.indexed = Some(indexed::Layout {
                vertices: n,
                bytes: 2100,
            });
        }
        let plan = |budget| {
            select(
                std::slice::from_ref(&p),
                Options { budget, pixels: 2. },
                lens(),
                720,
                &BTreeSet::new(),
            )
        };
        assert!(plan(slot * 2 - 1).priority.is_empty());
        assert_eq!(plan(slot * 2).priority, [0]);
        assert_eq!(plan(slot * 6 - 1).priority, [0]);
        assert_eq!(plan(slot * 6).priority, [1]);
    }
    #[test]
    fn near_plane_crossings_stay_visible_and_sizes_are_bounded() {
        assert!(projected(&chunk(Z * 0.11), lens(), 720).is_some());
        assert!(projected(&chunk(-Z * 400.), lens(), 720).is_none());
        for bad in [("129", "1"), ("0", "NaN"), ("-1", "1"), ("4", "0")] {
            assert!(Options::parse(bad.0, bad.1).is_err());
        }
    }
}
