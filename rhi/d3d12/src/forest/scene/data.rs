mod default_pool;
mod planes;

use super::*;
use default_pool::{ACTIVE_LIMIT, DefaultPool};
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    ptr,
};

pub(super) struct SurfaceMaps {
    pub maps: [Texture; 3],
    pub normal_source: u8,
    pub layered: bool,
    pub solid: bool,
    pub flags: [u8; 16],
}

#[derive(Default)]
pub(super) struct Assets {
    pub by_name: HashMap<String, usize>,
    pub sets: Vec<SurfaceMaps>,
    pub sky: Option<Texture>,
    pub ambient: Option<Texture>,
    pub bytes: u64,
    pub flat_maps: u32,
    pub normal_bytes_saved: u64,
    flat_source: Option<u8>,
    pub placement: planes::Placement,
}

// Both BC5 channels decode to 128/255 at every texel. A repeating
// nonuniform block is insufficient because its footprint depends on scale.
const FLAT: [u8; 16] = [128, 128, 0, 0, 0, 0, 0, 0, 128, 128, 0, 0, 0, 0, 0, 0];

fn flat_normal(normal: &[u8], expected: usize, layers: u32) -> bool {
    layers == 1
        && normal.len() == expected
        && normal.len().is_multiple_of(16)
        && normal.starts_with(&FLAT)
        && normal[16..] == normal[..normal.len() - 16]
}

pub(super) const FLAGS_STEP: usize = D3D12_CONSTANT_BUFFER_DATA_PLACEMENT_ALIGNMENT as usize;

fn pack_flags(flags: impl ExactSizeIterator<Item = [u8; 16]>) -> Vec<u8> {
    let mut bytes = vec![0; flags.len() * FLAGS_STEP];
    for (slot, value) in bytes.as_chunks_mut::<FLAGS_STEP>().0.iter_mut().zip(flags) {
        slot[..value.len()].copy_from_slice(&value);
    }
    bytes
}

impl Assets {
    // Build a single upload after reordering the sets into descriptor order.
    pub fn upload_flags(&self, device: &ID3D12Device) -> Result<ID3D12Resource> {
        let bytes = pack_flags(self.sets.iter().map(|set| set.flags));
        upload_buffer(device, &bytes)
    }

    pub fn material(
        &mut self,
        d: &ID3D12Device,
        slot: &mut Slot,
        input: Material<'_>,
        staging: &mut transfer::MaterialStaging,
    ) -> Result<()> {
        let Material {
            key,
            side,
            mips,
            layers,
            maps: [colour, normal, packed],
            flags,
        } = input;
        ensure!(
            self.sets.len() < 256 && !key.is_empty() && !self.by_name.contains_key(key),
            "Invalid or duplicate material {key}"
        );
        ensure!(
            (4..=8192).contains(&side)
                && side.is_power_of_two()
                && mips == side.ilog2() - 1
                && matches!(layers, 1 | 4),
            "Invalid BC mip or layer count"
        );
        // Each 4x4 BC3 or BC5 block takes 16 bytes. The chain stops at 4x4.
        let expected = (0..mips)
            .map(|level| ((side >> level) as usize).pow(2))
            .sum::<usize>()
            * layers as usize;
        for bytes in input.maps {
            ensure!(
                bytes.len() == expected,
                "Texture upload needs {expected} packed bytes, got {}",
                bytes.len()
            );
        }
        let flat = flat_normal(normal, expected, layers);
        let shared = if flat { self.flat_source } else { None };
        let desc = |format| {
            let mut desc = Texture::image(format, [side, side]);
            desc.DepthOrArraySize = layers as u16;
            desc.MipLevels = mips as u16;
            desc
        };
        let base = desc(DXGI_FORMAT_BC3_UNORM_SRGB);
        let arm = desc(DXGI_FORMAT_BC3_UNORM);
        let material = self.sets.len() as u8;
        let [base, arm, bump] = if let Some(owner) = shared {
            let [base, arm] = self.placement.allocate(d, slot, [base, arm])?;
            let source = &self.sets[usize::from(owner)].maps[1];
            [
                base,
                arm,
                Texture {
                    raw: source.raw.clone(),
                    desc: source.desc,
                },
            ]
        } else {
            let bump = if flat {
                Texture::image(DXGI_FORMAT_BC5_UNORM, [4; 2])
            } else {
                desc(DXGI_FORMAT_BC5_UNORM)
            };
            self.placement.allocate(d, slot, [base, arm, bump])?
        };
        let mut copy = |texture: Texture, bytes: &[u8]| {
            texture.sampled_with(slot, |tex, slot| {
                let count = u32::from(tex.desc.DepthOrArraySize) * u32::from(tex.desc.MipLevels);
                staging.upload(d, slot, &tex.raw, count, bytes)
            })
        };
        let base = copy(base, colour)?;
        let arm = copy(arm, packed)?;
        let bump = if shared.is_some() {
            bump
        } else {
            copy(bump, if flat { &FLAT } else { normal })?
        };
        if flat {
            self.flat_maps += 1;
            self.normal_bytes_saved += normal.len() as u64;
            if shared.is_none() {
                self.flat_source = Some(material);
                self.normal_bytes_saved -= FLAT.len() as u64;
            }
        }
        let normal_source = shared.unwrap_or(material);
        let maps = [base, bump, arm];
        let solid = f32::from_le_bytes(flags[..4].try_into().unwrap()) == 0.;
        self.bytes += input.maps.iter().map(|p| p.len() as u64).sum::<u64>();
        self.by_name.insert(key.to_owned(), self.sets.len());
        self.sets.push(SurfaceMaps {
            normal_source,
            maps,
            flags,
            layered: layers == 4,
            solid,
        });
        Ok(())
    }
    pub fn order_by_key(&mut self) {
        let mut names = self.by_name.iter_mut().collect::<Vec<_>>();
        names.sort_unstable_by(|a, b| a.0.cmp(b.0));
        let mut slot = [0u8; 256];
        let mut previous = self.sets.drain(..).map(Some).collect::<Vec<_>>();
        for (next, (_, index)) in names.into_iter().enumerate() {
            slot[*index] = next as u8;
            self.sets
                .push(previous[*index].take().expect("Unique material slot"));
            *index = next;
        }
        for surface in &mut self.sets {
            surface.normal_source = slot[usize::from(surface.normal_source)];
        }
        self.flat_source = self.flat_source.map(|source| slot[usize::from(source)]);
    }

    pub fn environment(
        &mut self,
        d: &ID3D12Device,
        slot: &mut Slot,
        sky: Image<'_>,
        ambient: Image<'_>,
    ) -> Result<()> {
        let mut make = |format, image: Image<'_>| -> Result<Texture> {
            ensure!(
                image.size.iter().all(|n| (1..=8192).contains(n)) && (1..=14).contains(&image.mips),
                "Invalid forest image dimensions"
            );
            let mut desc = Texture::image(format, image.size);
            desc.MipLevels = image.mips as u16;
            self.bytes += image.data.len() as u64;
            Texture::sampled(d, slot, desc, image.data)
        };
        self.sky = Some(make(DXGI_FORMAT_R9G9B9E5_SHAREDEXP, sky)?);
        self.ambient = Some(make(DXGI_FORMAT_R8G8B8A8_UNORM, ambient)?);
        Ok(())
    }
}

// Share the first frame's small allocations. Even if one page pins every
// batch, the total number of bytes tied up in the initial buffers stays bounded.
const FIRST_BATCH: usize = 2 << 20;
const FIRST_POOL: usize = 24 << 20;

type Source<'a> = (u64, &'a Arc<Vec<u8>>);

fn initial_batches<'a>(
    sources: impl IntoIterator<Item = Source<'a>>,
    limit: usize,
    budget: usize,
) -> Vec<Vec<Source<'a>>> {
    let mut seen = HashSet::new();
    let mut remaining = budget;
    let mut groups = Vec::new();
    let mut batch = Vec::new();
    let mut bytes = 0;
    for (key, page) in sources {
        let n = page.len();
        if n == 0 || !n.is_multiple_of(4) || n > limit.min(remaining) || !seen.insert(key) {
            continue;
        }
        if seen.len() > 4096 {
            break;
        }
        if n > limit - bytes {
            if batch.len() > 1 {
                groups.push(std::mem::take(&mut batch));
            } else {
                batch.clear();
            }
            bytes = 0;
        }
        bytes += n;
        remaining -= n;
        batch.push((key, page));
    }
    if batch.len() > 1 {
        groups.push(batch);
    }
    groups
}

/// Track dead slices of still-resident buffers. Each live page keeps a COM
/// reference. The last eviction hands that reference to an in-flight slot.
struct Batch {
    bytes: u64,
    live: u64,
}

impl Batch {
    fn retained(&self) -> u64 {
        if self.live == 0 {
            0
        } else {
            self.bytes - self.live
        }
    }
}

struct Page {
    group: Option<usize>,
    pooled: Option<u64>,
    raw: ID3D12Resource,
    source: Arc<Vec<u8>>,
    address: u64,
    size: u64,
    parts: Vec<(Range<u64>, Range<u64>)>,
}

#[derive(Default)]
pub(super) struct Pages {
    meshes: HashMap<u64, Page>,
    keep: HashSet<u64>,
    bytes: u64,
    pub work: PageWork,
    pub measuring: bool,
    total: u64,
    peak: u64,
    grouped: u32,
    groups: Vec<Batch>,
    staging: Option<PageStage>,
    default_pool: Option<DefaultPool>,
    pool_frame: bool,
}

impl Pages {
    pub fn new(platform: &Platform, lean: bool, streaming: bool) -> Result<Self> {
        let device = &platform.device;
        let staging = PageStage::open(device, lean)?;
        let available = if streaming {
            crate::capabilities::available_local(&platform.adapter)
        } else {
            None
        };
        Ok(Self {
            staging,
            default_pool: DefaultPool::open(device, lean, available)?,
            ..Default::default()
        })
    }

    pub fn logical_pages(&self) -> std::collections::BTreeMap<u64, u64> {
        self.meshes
            .iter()
            .map(|(&key, page)| (key, page.size))
            .collect()
    }

    pub fn default_bytes(&self) -> u64 {
        self.default_pool.as_ref().map_or(0, DefaultPool::capacity)
    }

    pub fn arena_bytes(&self) -> usize {
        self.staging.as_ref().map_or(0, PageStage::capacity)
    }

    pub fn start_slot(&mut self, i: usize) {
        // The first population uses the existing staging and DEFAULT paths.
        self.pool_frame = self.total != 0;
        if self.pool_frame {
            if let Some(stage) = &mut self.staging {
                stage.start(i);
            }
            if let Some(pool) = &mut self.default_pool {
                pool.start(i);
            }
        }
    }
    pub fn finish_uploads(&mut self, list: &ID3D12GraphicsCommandList) {
        if let Some(pool) = &mut self.default_pool
            && pool.needs_transition()
        {
            let start = self.measuring.then(Instant::now);
            pool.finish(list);
            if let Some(start) = start {
                let elapsed = start.elapsed().as_nanos() as u64;
                self.work.upload_cpu.record_ns += elapsed;
                self.work.upload_ns += elapsed;
            }
        }
    }

    pub fn stats(&self) -> Value {
        let mut stats = json!({"pages":self.meshes.len(),"active_page_bytes":self.bytes,"peak_active_bytes":self.peak,
            "last_upload_bytes":self.work.bytes,"total_upload_bytes":self.total,
            "batched_pages":self.grouped,"batches":self.groups.len(),"batched_bytes":self.groups.iter().map(|b| b.bytes).sum::<u64>(),
            "retained_batch_bytes":self.groups.iter().map(Batch::retained).sum::<u64>()});
        if let Some(pool) = &self.default_pool {
            stats["default_pool"] = pool.stats();
        }
        stats
    }
    pub fn begin(&mut self, slot: &mut Slot, resident: &[u64]) {
        self.work = PageWork::default();
        self.keep.clear();
        self.keep.extend(resident.iter().copied());
        self.meshes.retain(|key, page| {
            if self.keep.contains(key) {
                return true;
            }
            if let Some(offset) = page.pooled {
                self.default_pool
                    .as_mut()
                    .expect("Page pool")
                    .retire(offset, page.size);
            } else {
                // The next submission's fence also covers all earlier direct lists.
                slot.uploads.push(page.raw.clone());
            }
            self.bytes -= page.size;
            if let Some(i) = page.group {
                self.groups[i].live -= page.size;
            }
            false
        });
    }

    pub fn start_pages(
        &mut self,
        d: &ID3D12Device,
        slot: &mut Slot,
        frame: &Frame<'_>,
    ) -> Result<()> {
        if self.total != 0 {
            return Ok(());
        }
        let start = self.measuring.then(Instant::now);
        let sources = frame
            .draws
            .iter()
            .flat_map(|draws| draws.iter())
            .map(|item| (item.key, item.page));
        for batch in initial_batches(sources, FIRST_BATCH, FIRST_POOL) {
            ensure!(
                batch.iter().all(|(key, _)| self.keep.contains(key)),
                "Draw references a nonresident forest page"
            );
            let parts = batch
                .iter()
                .map(|(_, src)| src.as_slice())
                .collect::<Vec<_>>();
            let raw = mesh_parts(d, slot, &parts)?;
            let base = address(&raw);
            let mut offset = 0;
            for (key, source) in batch {
                let size = source.len() as u64;
                self.meshes.insert(
                    key,
                    Page {
                        address: base + offset,
                        source: Arc::clone(source),
                        raw: raw.clone(),
                        size,
                        parts: vec![],
                        group: Some(self.groups.len()),
                        pooled: None,
                    },
                );
                self.work.pages += 1;
                self.work.bytes += size;
                offset += size;
            }
            self.groups.push(Batch {
                bytes: offset,
                live: offset,
            });
        }
        self.bytes = self.work.bytes;
        self.total = self.bytes;
        self.peak = self.bytes;
        self.grouped = self.work.pages;
        if let Some(t) = start.filter(|_| self.grouped != 0) {
            self.work.upload_ns += t.elapsed().as_nanos() as u64;
        }
        Ok(())
    }

    pub fn get(&mut self, d: &ID3D12Device, slot: &mut Slot, input: &MeshDraw<'_>) -> Result<u64> {
        ensure!(
            self.keep.contains(&input.key),
            "Draw references a nonresident forest page"
        );
        let n = input.page.len() as u64;
        let v = &input.vertices;
        let i = &input.indices;
        ensure!(
            (1..=128 << 20).contains(&n)
                && v.start.is_multiple_of(4)
                && v.start < v.end
                && v.end <= i.start
                && i.start.is_multiple_of(4)
                && i.start < i.end
                && i.end <= n
                && (v.end - v.start).is_multiple_of(36)
                && (i.end - i.start).is_multiple_of(12),
            "Invalid mesh view"
        );
        let page = match self.meshes.entry(input.key) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                ensure!(
                    self.bytes + n <= ACTIVE_LIMIT,
                    "Too many active direct mesh pages"
                );
                let start = self.measuring.then(Instant::now);
                let offset = if self.pool_frame {
                    self.default_pool.as_ref().and_then(|pool| pool.offset(n))
                } else {
                    None
                };
                let staging = self
                    .staging
                    .as_mut()
                    .and_then(|a| a.reserve(input.page.len()));
                let reused = staging.is_some();
                let cpu = self.measuring.then_some(&mut self.work.upload_cpu);
                let destination = self
                    .default_pool
                    .as_ref()
                    .zip(offset)
                    .map(|(pool, start)| pool.destination(start));
                let raw = mesh_page(d, slot, input.page, staging, destination, cpu)?;
                if let Some((pool, start)) = self.default_pool.as_mut().zip(offset) {
                    pool.commit(start, n);
                }
                self.work.dynamic_pages += 1;
                if reused {
                    self.work.arena_pages += 1;
                    self.work.arena_bytes += n;
                }
                if let Some(t) = start {
                    self.work.upload_ns += t.elapsed().as_nanos() as u64;
                }
                self.bytes += n;
                self.work.pages += 1;
                self.work.bytes += n;
                self.total += n;
                self.peak = self.peak.max(self.bytes);
                e.insert(Page {
                    address: address(&raw) + offset.unwrap_or(0),
                    group: None,
                    pooled: offset,
                    source: Arc::clone(input.page),
                    raw,
                    size: n,
                    parts: vec![],
                })
            }
        };
        if !Arc::ptr_eq(&page.source, input.page) {
            ensure!(page.source == *input.page, "Resident page changed content");
            page.source = Arc::clone(input.page);
        }
        if !page.parts.iter().any(|(a, b)| a == v && b == i) {
            let start = self.measuring.then(Instant::now);
            let count = (v.end - v.start) / 36;
            ensure!(
                input.page[i.start as usize..i.end as usize]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|index| u64::from(u32::from_le_bytes(*index)) < count),
                "Invalid forest index"
            );
            if let Some(t) = start {
                self.work.index_ns += t.elapsed().as_nanos() as u64;
            }
            page.parts.push((v.clone(), i.clone()));
        }
        Ok(page.address)
    }
}

pub(super) struct SlotData {
    pub uniforms: ID3D12Resource,
    pub jobs: ID3D12Resource,
    pub instances: ID3D12Resource,
    capacity: usize,
}

pub(super) fn arena(d: &ID3D12Device, capacity: usize) -> Result<ID3D12Resource> {
    buffer(
        d,
        capacity as u64,
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_STATE_GENERIC_READ,
        D3D12_RESOURCE_FLAG_NONE,
    )
}

pub(super) fn fill(resource: &ID3D12Resource, data: &[u8]) -> Result<()> {
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: The slot's previous fence completed before mapping. This is an
    // upload buffer dedicated to this slot, with a checked copy length.
    unsafe {
        ensure!(
            data.len() as u64 <= resource.GetDesc().Width,
            "Frame upload overflow"
        );
        resource.Map(0, Some(&D3D12_RANGE::default()), Some(&mut out))?;
        ensure!(!out.is_null(), "Missing upload pointer");
        ptr::copy_nonoverlapping(data.as_ptr(), out.cast(), data.len());
        resource.Unmap(
            0,
            Some(&D3D12_RANGE {
                Begin: 0,
                End: data.len(),
            }),
        );
    }
    Ok(())
}

fn check_jobs(jobs: &[u8], sprites: u32) -> Result<()> {
    ensure!(
        sprites <= MAX_SPRITES
            && jobs.len().is_multiple_of(JOB_BYTES)
            && jobs.len() / JOB_BYTES <= MAX_JOBS,
        "Invalid particle job count"
    );
    let mut first = 0;
    for job in jobs.as_chunks::<JOB_BYTES>().0 {
        let word = |i: usize| u32::from_le_bytes(job[i..i + 4].try_into().unwrap());
        let lifetime = word(124);
        let count = word(132)
            .checked_add(word(136))
            .context("Particle span overflow")?;
        ensure!(
            count > 0
                && count <= MAX_SPRITES - first
                && word(140) == first
                && (lifetime & 65535) > 0
                && (lifetime >> 16) >= (lifetime & 65535)
                && (word(132) == 0 || word(116) > 0),
            "Invalid particle span"
        );
        first += count;
    }
    ensure!(first == sprites, "Incomplete particle jobs");
    Ok(())
}

impl SlotData {
    pub fn new(d: &ID3D12Device) -> Result<Self> {
        let capacity = 64 << 10;
        Ok(Self {
            uniforms: arena(d, CAMERA_STEP * CAMERAS)?,
            jobs: arena(d, JOB_BYTES * MAX_JOBS)?,
            instances: arena(d, capacity)?,
            capacity,
        })
    }
    pub fn write(
        &mut self,
        d: &ID3D12Device,
        frame: &Frame<'_>,
        first: bool,
        history: Option<&mut history::History>,
    ) -> Result<()> {
        let count = if first { CAMERAS } else { 4 };
        ensure!(frame.cameras.len() == count, "Unexpected camera count");
        let mut data = [0u8; CAMERA_STEP * CAMERAS];
        for (view, bytes) in frame.cameras.iter().enumerate() {
            ensure!(bytes.len() == CAMERA_BYTES, "Unexpected camera size");
            let offset = view * CAMERA_STEP;
            data[offset..offset + CAMERA_BYTES].copy_from_slice(bytes);
        }
        if let Some(history) = history {
            history.prepare(&mut data[..CAMERA_STEP]);
        }
        fill(&self.uniforms, &data[..count * CAMERA_STEP])?;
        check_jobs(frame.jobs, frame.sprites)?;
        if !frame.jobs.is_empty() {
            fill(&self.jobs, frame.jobs)?;
        }
        let n = frame.instances.len();
        ensure!(
            (64..=64 << 20).contains(&n) && n.is_multiple_of(64),
            "Invalid instance array"
        );
        if self.capacity < n {
            let capacity = n.next_power_of_two();
            self.instances = arena(d, capacity)?;
            self.capacity = capacity;
        }
        fill(&self.instances, frame.instances)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_constants_follow_descriptor_order_through_the_last_slot() {
        let bytes = pack_flags((0..=u8::MAX).rev().map(|index| [index; 16]));
        assert_eq!(bytes.len(), 256 * 256);
        for (index, slot) in bytes.as_chunks::<256>().0.iter().enumerate() {
            assert_eq!(slot[..16], [255 - index as u8; 16]);
            assert!(slot[16..].iter().all(|&byte| byte == 0));
        }
    }

    #[test]
    fn flat_requires_a_complete_constant_single_layer_chain() {
        let mut bytes = FLAT.repeat(5);
        assert!(flat_normal(&bytes, 80, 1));
        assert!(flat_normal(&FLAT, 16, 1));
        assert!(!flat_normal(&[], 0, 1));
        assert!(!flat_normal(&bytes[..17], 17, 1));
        assert!(!flat_normal(&bytes, 64, 1));
        assert!(!flat_normal(&bytes[..64], 80, 1));
        assert!(!flat_normal(&bytes, 80, 4));
        bytes[79] = 1;
        assert!(!flat_normal(&bytes, 80, 1));
        let mut varied = FLAT;
        varied[8] = 255;
        varied[11] = 13;
        assert!(!flat_normal(&varied.repeat(5), 80, 1));
    }

    #[test]
    fn first_upload_groups_distinct_aligned_pages_in_draw_order() {
        let a = Arc::new(vec![1u8; 4]);
        let b = Arc::new(vec![2u8; 8]);
        let big = Arc::new(vec![0u8; 16]);
        let unaligned = Arc::new(vec![0u8; 7]);
        let sources = [
            (10, &b),
            (11, &big),
            (10, &b),
            (12, &unaligned),
            (13, &a),
            (14, &a),
            (15, &a),
            (16, &b),
        ];
        let groups = initial_batches(sources, 12, 20);
        assert_eq!(
            groups,
            vec![vec![(10, &b), (13, &a)], vec![(14, &a), (15, &a)]]
        );
        assert!(initial_batches([(1, &a), (1, &a)], 8, 8).is_empty());
        assert!(initial_batches([(1, &a), (2, &a)], 8, 7).is_empty());
        assert!(initial_batches([(1, &a), (2, &b)], 8, 12).is_empty());
    }
    #[test]
    fn initial_pool_caps_page_count_and_never_includes_an_empty_source() {
        let empty = Arc::new(vec![]);
        let page = Arc::new(vec![0u8; 4]);
        let items = std::iter::once((42, &empty)).chain((0..5000).map(|k| (k, &page)));
        let groups = initial_batches(items, FIRST_BATCH, FIRST_POOL);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 4096);
        assert_eq!(groups[0][42].1.len(), 4);
        assert_eq!(groups[0][4095].0, 4095);
    }
    #[test]
    fn only_partly_evicted_batches_pin_unused_ranges() {
        let mut batch = Batch {
            bytes: 16,
            live: 16,
        };
        assert_eq!(batch.retained(), 0);
        batch.live -= 12;
        assert_eq!(batch.retained(), 12);
        batch.live -= 4;
        assert_eq!(batch.retained(), 0);
    }
    #[test]
    fn particle_dispatch_covers_each_sprite_once() {
        let mut jobs = [0u8; 2 * JOB_BYTES];
        for chunk in jobs.as_chunks_mut::<JOB_BYTES>().0 {
            chunk[124..128].copy_from_slice(&0x0010_0001u32.to_le_bytes());
            chunk[136] = 5;
        }
        assert!(check_jobs(&jobs, 10).is_err());
        jobs[JOB_BYTES + 140] = 5;
        check_jobs(&jobs, 10).unwrap();
        assert!(check_jobs(&jobs, 9).is_err());
        jobs[JOB_BYTES + 135] = 255;
        assert!(check_jobs(&jobs, 10).is_err());
        assert!(check_jobs(&[], 0).is_ok());
    }
}

#[cfg(test)]
mod allocation_tests {
    use super::*;

    #[test]
    #[ignore = "run with Windows Graphics Tools on the software adapter"]
    fn queued_pages_wait_for_retirement_and_keep_their_exact_views() -> Result<()> {
        let platform = Platform::open(Options {
            adapter: crate::Adapter::Warp,
            validation: crate::Validation::Debug,
        })?;
        let queue = Queue::new(&platform.device)?;
        let pages = Pages {
            default_pool: DefaultPool::allocate(&platform.device, 240)?,
            ..Default::default()
        };
        let mut run = Lifetime {
            platform,
            queue: ManuallyDrop::new(queue),
            resources: ManuallyDrop::new(pages),
        };
        let page = Arc::new(vec![0; 120]);
        let mut earlier = 0;
        for turn in 0..=2 + IN_FLIGHT {
            let index = run.queue.index();
            run.queue.retire(&run.platform, index)?;
            let slot = run.queue.start()?;
            let pages = &mut *run.resources;
            pages.start_slot(index);
            let keys: &[u64] = match turn {
                0 => &[1],
                1 => &[2, 3],
                n if n == 2 + IN_FLIGHT => &[3, 5],
                _ => &[3, 4],
            };
            pages.begin(slot, keys);
            for &key in keys {
                let draw = MeshDraw {
                    key,
                    page: &page,
                    material: "a",
                    vertices: 0..108,
                    indices: 108..120,
                    instances: 0..1,
                };
                let address = pages.get(&run.platform.device, slot, &draw)?;
                let pooled = pages.meshes[&key].pooled;
                match key {
                    1 | 4 => assert_eq!(pooled, None),
                    2 => {
                        assert_eq!(pooled, Some(0));
                        earlier = address;
                    }
                    3 => {
                        assert_eq!(pooled, Some(120));
                        assert_eq!(address, earlier + 120);
                    }
                    5 => {
                        assert_eq!(pooled, Some(0));
                        assert_eq!(address, earlier);
                    }
                    _ => unreachable!(),
                }
            }
            pages.finish_uploads(&slot.list);
            let stats = pages.stats();
            let pending = if (2..2 + IN_FLIGHT).contains(&turn) {
                120
            } else {
                0
            };
            assert_eq!(stats["default_pool"]["retiring_bytes"], pending);
            run.queue.submit()?;
        }
        for index in 0..IN_FLIGHT {
            run.queue.retire(&run.platform, index)?;
        }
        assert_eq!(run.resources.stats()["default_pool"]["placements"], 3);
        assert_eq!(run.platform.check_messages()?, 0);
        Ok(())
    }
}
