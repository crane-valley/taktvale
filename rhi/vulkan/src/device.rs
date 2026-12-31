use crate::{
    barrier::{self, Part, range},
    format::format,
    gpu::{Frame, Gpu, Queries, SetLayout, SetPool, Ticket, View, fault, lock},
    instance::Instance,
    loader::{Batch, Bin, Copied, Handover, Loader},
    memory::{Arena, Heap, Image, Room, Side},
    open::{Config, open},
    pass::{Key, Ops},
    pipeline::{self, Layout, Root},
    record::{Recording, Track},
    screen::Screen,
};
use ash::vk;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    thread,
};
use taktvale_gpu::*;

pub const IN_FLIGHT: usize = 3;
pub const STAMPS: u32 = 512;
const TRACKS: usize = 6;
const SETS: u32 = 128;

#[derive(Clone, Copy, Default, Debug)]
pub struct VideoMemory {
    pub used: u64,
    pub budget: u64,
}

pub(crate) struct Picture {
    pub image: Image,
    pub desc: TextureDesc<'static>,
}
pub(crate) struct GroupEntry {
    pub set: vk::DescriptorSet,
    pool: usize,
    _views: Vec<View>,
}
pub(crate) struct PipelineEntry {
    pub program: crate::gpu::Program,
    pub signature: Signature,
    pub streams: usize,
}
pub(crate) struct ComputeEntry {
    pub program: crate::gpu::Program,
    pub signature: Signature,
}
pub(crate) struct TargetEntry {
    pub key: Key,
    pub size: [u32; 2],
    pub frames: Vec<Frame>,
    pub surface: Option<(Surface, u32)>,
    _views: Vec<View>,
}
pub(crate) struct Reading {
    pub room: Room,
    pub submission: Option<u64>,
    pub size: u64,
}

pub(crate) struct FrameSlot {
    pub submission: u64,
    pub ticket: Option<Arc<Ticket>>,
    pub tracks: Mutex<Vec<Track>>,
    pub arena: Mutex<Arena>,
    pub stamps: Option<Queries>,
    pub next: AtomicU32,
    pub spans: Vec<(u16, u32, u32)>,
    pub pending: bool,
    pub semaphores: Vec<vk::Semaphore>,
}

enum Garbage {
    Kept { _it: Box<dyn Send + Sync> },
    Group(GroupEntry),
}

pub(crate) struct Arrival {
    pub copied: Copied,
    pub handover: Handover,
}

pub struct Vulkan {
    pub(crate) gpu: Arc<Gpu>,
    bin: Arc<Bin>,
    id: DeviceId,
    pub(crate) last: u64,
    pub(crate) recordings: u64,
    done: AtomicU64,
    pub(crate) turns: Vec<FrameSlot>,
    pools: Vec<SetPool>,
    empty: SetLayout,
    pub(crate) range: SetLayout,
    pub(crate) buffers: Pool<BufferKind, Room>,
    pub(crate) textures: Pool<TextureKind, Picture>,
    layouts: Pool<GroupLayoutKind, Layout>,
    pub(crate) groups: Pool<GroupKind, GroupEntry>,
    pub(crate) signatures: Pool<SignatureKind, Root>,
    pub(crate) pipelines: Pool<PipelineKind, PipelineEntry>,
    pub(crate) computes: Pool<ComputePipelineKind, ComputeEntry>,
    pub(crate) targets: Pool<TargetKind, TargetEntry>,
    pub(crate) screens: Pool<SurfaceKind, Screen>,
    pub(crate) readings: Mutex<Pool<ReadbackKind, Reading>>,
    pub(crate) fresh: Mutex<Vec<Readback>>,
    pub(crate) spare: Mutex<Vec<Room>>,
    garbage: Vec<(u64, Garbage)>,
    pub(crate) arrivals: Vec<Arrival>,
    timings: VecDeque<Timings>,
    created: Created,
    sealed: bool,
}

pub(crate) fn nameless(d: &TextureDesc) -> TextureDesc<'static> {
    TextureDesc {
        name: "",
        shape: d.shape,
        format: d.format,
        size: d.size,
        layers: d.layers,
        mips: d.mips,
        samples: d.samples,
        uses: d.uses,
    }
}

impl Vulkan {
    pub fn open(on: &Instance, config: Config) -> Result<Self> {
        let gpu = open(on, &config)?;
        gpu.prepare(2 * IN_FLIGHT)?;
        let mut turns = vec![];
        for _ in 0..IN_FLIGHT {
            let info = vk::QueryPoolCreateInfo::default()
                .query_type(vk::QueryType::TIMESTAMP)
                .query_count(STAMPS);
            let stamps = gpu.known.support.caps.timing.then(|| {
                // SAFETY: The structure outlives the call.
                let made = unsafe { gpu.device.create_query_pool(&info, None) };
                Queries::new(&gpu, "timers", made)
            });
            let tracks = (0..TRACKS).map(|_| Track::new(&gpu));
            turns.push(FrameSlot {
                submission: 0,
                ticket: None,
                tracks: Mutex::new(tracks.collect::<Result<_>>()?),
                arena: Mutex::new(Arena::new(&gpu)?),
                stamps: stamps.transpose()?,
                next: 2.into(),
                spans: vec![],
                pending: false,
                semaphores: vec![],
            })
        }
        let none = GroupLayoutDesc {
            name: "empty",
            slots: &[],
        };
        let id = DeviceId::next();
        Ok(Self {
            bin: Arc::default(),
            id,
            last: 0,
            recordings: 0,
            done: 0.into(),
            turns,
            pools: vec![],
            empty: pipeline::layout(&gpu, &none)?.set,
            range: pipeline::range_layout(&gpu)?,
            buffers: Pool::new(id),
            textures: Pool::new(id),
            layouts: Pool::new(id),
            groups: Pool::new(id),
            signatures: Pool::new(id),
            pipelines: Pool::new(id),
            computes: Pool::new(id),
            targets: Pool::new(id),
            screens: Pool::new(id),
            readings: Mutex::new(Pool::new(id)),
            fresh: Mutex::default(),
            spare: Mutex::default(),
            garbage: vec![],
            arrivals: vec![],
            timings: VecDeque::new(),
            created: Created::default(),
            sealed: false,
            gpu,
        })
    }

    pub fn made(&self) -> u64 {
        self.gpu.made()
    }
    pub fn messages(&self) -> Result<u64> {
        let said = self.gpu.instance.messages();
        if said.is_empty() {
            Ok(0)
        } else {
            Err(Error::Invalid(said.join("\n")))
        }
    }
    pub fn describe(&self) -> String {
        let (g, k) = (&self.gpu, &self.gpu.known);
        let v = k.version;
        let l = &k.support.limits;
        format!(
            "{}, Vulkan {}.{}.{}, queue families: draws {}, copies {}, memory types {}, \
             tile memory {}, constants up to {} at {}, inline {}, textures up to {}",
            k.name,
            vk::api_version_major(v),
            vk::api_version_minor(v),
            vk::api_version_patch(v),
            g.draws.family,
            g.copies.family,
            k.memory.memory_type_count,
            k.support.caps.tile_memory,
            l.constant_range,
            l.constant_align,
            l.inline_bytes,
            l.texture_side
        )
    }
    pub fn video_memory(&self) -> Result<VideoMemory> {
        let g = &self.gpu;
        let own =
            |h: &&(vk::MemoryHeap, usize)| h.0.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL);
        let heaps = g.known.memory.memory_heaps_as_slice().iter().copied();
        let heaps: Vec<_> = heaps.zip(0..).collect();
        if !g.budget {
            let budget = heaps.iter().filter(own).map(|h| h.0.size).sum();
            let used = lock(&g.memory).used;
            return Ok(VideoMemory { used, budget });
        }
        let mut now = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
        let mut all = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut now);
        // SAFETY: The structures outlive the call, which fills them.
        unsafe {
            g.instance
                .raw
                .get_physical_device_memory_properties2(g.physical, &mut all)
        }
        let sum = |of: &[u64]| heaps.iter().filter(own).map(|h| of[h.1]).sum();
        Ok(VideoMemory {
            used: sum(&now.heap_usage),
            budget: sum(&now.heap_budget),
        })
    }

    pub fn shown(&mut self, surface: Surface) -> Result<Vec<u8>> {
        let screen = self.screens.get(surface)?;
        let at = screen
            .shown
            .ok_or_else(|| Error::invalid("nothing was shown offscreen yet"))?;
        let SurfaceInfo { format, size, .. } = screen.info;
        let desc = TextureDesc::flat("surface", format, size, TextureUse::COLOR);
        let image = screen.images[at];
        let recording = taktvale_gpu::Device::record(self)?;
        let mut c = taktvale_gpu::Recording::commands(&recording)?;
        let bytes = c.copy_out(image, &desc, (0, 0), [0, 0], desc.size)?;
        let done = taktvale_gpu::Commands::finish(c);
        let submission = taktvale_gpu::Recording::submit(recording, [done])?;
        self.wait(submission)?;
        self.read(bytes)?
            .ok_or_else(|| Error::invalid("the picture did not arrive"))
    }

    fn completed(&self) -> Result<u64> {
        let mut done = self.done.load(Ordering::Relaxed);
        for t in &self.turns {
            if let Some(ticket) = &t.ticket
                && t.submission > done
                && ticket.done()?
            {
                done = t.submission
            }
        }
        Ok(self.done.fetch_max(done, Ordering::Relaxed).max(done))
    }
    fn wait_for(&self, value: u64) -> Result<()> {
        if self.completed()? >= value {
            return Ok(());
        }
        let later = self.turns.iter().filter(|t| t.submission >= value);
        if let Some(t) = later.min_by_key(|t| t.submission)
            && let Some(ticket) = &t.ticket
        {
            ticket.wait()?;
            self.done.fetch_max(t.submission, Ordering::Relaxed);
        }
        Ok(())
    }
    fn harvest(&mut self) -> Result<()> {
        let done = self.completed()?;
        let mut order: Vec<usize> = (0..self.turns.len()).collect();
        order.sort_by_key(|&i| self.turns[i].submission);
        for i in order {
            let t = &mut self.turns[i];
            if !t.pending || t.submission > done {
                continue;
            }
            t.pending = false;
            let Some(stamps) = &t.stamps else { continue };
            let count = t.next.load(Ordering::Relaxed).min(STAMPS) as usize;
            let mut ticks = vec![[0u64; 2]; count];
            let flags = vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WITH_AVAILABILITY;
            // SAFETY: The submission that wrote the numbers is done.
            let got = unsafe {
                self.gpu
                    .device
                    .get_query_pool_results(stamps.raw, 0, &mut ticks, flags)
            };
            match got {
                Ok(()) | Err(vk::Result::NOT_READY) => {}
                Err(e) => return Err(fault("timers", e)),
            }
            let (period, bits) = self.gpu.known.clock;
            let span = |a: u32, b: u32| {
                let ([from, _], [to, _]) = (ticks[a as usize], ticks[b as usize]);
                ((to.wrapping_sub(from) & bits) as f64 * period / 1e6) as f32
            };
            let mut spans: Vec<(u16, f32)> = vec![];
            for &(timer, a, b) in &t.spans {
                match spans.iter_mut().find(|s| s.0 == timer) {
                    Some(s) => s.1 += span(a, b),
                    None => spans.push((timer, span(a, b))),
                }
            }
            self.timings.push_back(Timings {
                submission: Submission(t.submission),
                total: span(0, 1),
                spans,
            })
        }
        while self.timings.len() > 64 {
            self.timings.pop_front();
        }
        Ok(())
    }
    fn collect(&mut self) -> Result<()> {
        let done = self.completed()?;
        for (_, g) in self.garbage.extract_if(.., |g| g.0 <= done) {
            if let Garbage::Group(g) = g {
                // SAFETY: The last submission that used the set is done.
                unsafe {
                    let pool = self.pools[g.pool].raw;
                    self.gpu.device.free_descriptor_sets(pool, &[g.set])
                }
                .map_err(|e| fault("groups", e))?
            }
        }
        for t in &mut self.turns {
            if t.submission <= done {
                for s in t.semaphores.drain(..) {
                    self.gpu.give_semaphore(s)
                }
            }
        }
        self.bin.empty();
        Ok(())
    }
    fn forget(&mut self, g: Garbage) {
        let last = self.last + u64::from(!self.arrivals.is_empty());
        self.garbage.push((last, g))
    }
    fn keep(&mut self, it: impl Send + Sync + 'static) {
        self.forget(Garbage::Kept { _it: Box::new(it) })
    }
    fn picture(&mut self, image: Image, desc: &TextureDesc) -> Texture {
        self.created.textures += 1;
        self.textures.insert(Picture {
            image,
            desc: nameless(desc),
        })
    }

    pub(crate) fn prologue(&mut self, list: vk::CommandBuffer) -> Vec<vk::Semaphore> {
        let mut batch = barrier::Batch::default();
        let mut waits = vec![];
        for a in self.arrivals.drain(..) {
            for (m, image, range) in &a.handover.images {
                batch.accept_image(m, *image, *range)
            }
            for (m, buffer) in &a.handover.buffers {
                batch.accept_buffer(m, *buffer)
            }
            waits.push(a.copied.semaphore)
        }
        batch.record(&self.gpu, list);
        waits
    }

    fn set(
        &mut self,
        layout: vk::DescriptorSetLayout,
        name: &str,
    ) -> Result<(vk::DescriptorSet, usize)> {
        use vk::DescriptorType as T;
        let layouts = [layout];
        for at in (0..self.pools.len()).rev() {
            let info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(self.pools[at].raw)
                .set_layouts(&layouts);
            // SAFETY: The structure outlives the call.
            match unsafe { self.gpu.device.allocate_descriptor_sets(&info) } {
                Ok(sets) => {
                    self.gpu.name(sets[0], name);
                    return Ok((sets[0], at));
                }
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL) => {}
                Err(e) => return Err(fault(name, e)),
            }
        }
        let size = |ty, descriptor_count| vk::DescriptorPoolSize {
            ty,
            descriptor_count,
        };
        let sizes = [
            size(T::UNIFORM_BUFFER, SETS * 2),
            size(T::STORAGE_BUFFER, SETS * 2),
            size(T::STORAGE_IMAGE, SETS),
            size(T::SAMPLED_IMAGE, SETS * 8),
            size(T::SAMPLER, SETS * 4),
            size(T::INPUT_ATTACHMENT, SETS * 2),
        ];
        let info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(SETS)
            .pool_sizes(&sizes);
        // SAFETY: The structure outlives the call.
        let made = unsafe { self.gpu.device.create_descriptor_pool(&info, None) };
        let pool = SetPool::new(&self.gpu, "groups", made)?;
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool.raw)
            .set_layouts(&layouts);
        // SAFETY: The structure outlives the call.
        let sets = unsafe { self.gpu.device.allocate_descriptor_sets(&info) }
            .map_err(|e| fault(name, e))?;
        self.pools.push(pool);
        Ok((sets[0], self.pools.len() - 1))
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        let _ = self.wait_for(self.last);
        for a in &self.arrivals {
            let _ = a.copied.ticket.wait();
            // SAFETY: Signalled, and nothing will wait for it.
            unsafe { self.gpu.device.destroy_semaphore(a.copied.semaphore, None) }
        }
        for t in &mut self.turns {
            for s in t.semaphores.drain(..) {
                self.gpu.give_semaphore(s)
            }
        }
    }
}

pub(crate) struct ViewPart {
    dimension: Dimension,
    mips: (u32, u32),
    layers: (u32, u32),
}
pub(crate) fn look_at(
    gpu: &Arc<Gpu>,
    image: vk::Image,
    f: Format,
    v: &ViewPart,
    name: &str,
) -> Result<View> {
    let part = Part {
        mips: v.mips,
        layers: v.layers,
    };
    let info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(match v.dimension {
            Dimension::D2 => vk::ImageViewType::TYPE_2D,
            Dimension::D2Array => vk::ImageViewType::TYPE_2D_ARRAY,
            Dimension::Cube => vk::ImageViewType::CUBE,
            Dimension::CubeArray => vk::ImageViewType::CUBE_ARRAY,
            Dimension::D3 => vk::ImageViewType::TYPE_3D,
        })
        .format(format(f))
        .subresource_range(range(f, part));
    // SAFETY: The structure outlives the call.
    let made = unsafe { gpu.device.create_image_view(&info, None) };
    View::new(gpu, name, made)
}

pub(crate) fn one(mip: u32, layer: u32) -> ViewPart {
    ViewPart {
        dimension: Dimension::D2,
        mips: (mip, 1),
        layers: (layer, 1),
    }
}

impl Device for Vulkan {
    type Recording<'a> = Recording<'a>;
    type Loader = Loader;
    type Loaded = Batch;

    fn id(&self) -> DeviceId {
        self.id
    }
    fn support(&self) -> &Support {
        &self.gpu.known.support
    }

    fn create_buffer(&mut self, desc: &BufferDesc) -> Result<Buffer> {
        let room = Room::of(&self.gpu, desc, false)?;
        self.created.buffers += 1;
        Ok(self.buffers.insert(room))
    }
    fn create_texture(&mut self, desc: &TextureDesc) -> Result<Texture> {
        desc.check(&self.gpu.known.support)?;
        let image = Image::new(&self.gpu, desc, Default::default())?;
        Ok(self.picture(image, desc))
    }
    fn create_transients(&mut self, descs: &[TransientDesc]) -> Result<Vec<Transient>> {
        self.collect()?;
        let attached = TextureUse::COLOR | TextureUse::DEPTH | TextureUse::PIXEL_INPUT;
        let lazy = self.gpu.known.lazy;
        let (mut images, mut footprints) = (vec![], vec![]);
        for d in descs {
            d.texture.check(&self.gpu.known.support)?;
            let tile = d.on_tile && lazy != 0 && attached.contains(d.texture.uses);
            let more = if tile {
                vk::ImageUsageFlags::TRANSIENT_ATTACHMENT
            } else {
                Default::default()
            };
            let image = Image::bare(&self.gpu, &d.texture, more)?;
            let (needs, _) = image.needs();
            let tiles = needs.memory_type_bits & lazy;
            let kind = if tile && tiles != 0 {
                tiles.trailing_zeros()
            } else {
                image.device_type(needs.memory_type_bits)?
            };
            footprints.push(Footprint {
                size: needs.size,
                align: needs.alignment,
                class: kind,
                span: d.span,
            });
            images.push(image)
        }
        let placement = place(&footprints);
        let mut heaps = vec![];
        for &(kind, size) in &placement.sizes {
            let same = footprints.iter().filter(|f| f.class == kind);
            let align = same.map(|f| f.align).max().unwrap_or(1);
            let heap = match Heap::new(&self.gpu, kind, size, align) {
                Err(Error::OutOfMemory(_)) => {
                    self.wait_idle()?;
                    Heap::new(&self.gpu, kind, size, align)
                }
                made => made,
            };
            heaps.push((kind, Arc::new(heap?)))
        }
        let mut out = vec![];
        for (i, (d, mut image)) in descs.iter().zip(images).enumerate() {
            let heap = &heaps.iter().find(|h| h.0 == footprints[i].class).unwrap().1;
            image.share(heap, placement.offsets[i])?;
            out.push(Transient {
                texture: self.picture(image, &d.texture),
                shares: placement.shares[i].clone(),
            })
        }
        Ok(out)
    }
    fn create_target(&mut self, desc: &TargetDesc) -> Result<Target> {
        let name = desc.name;
        let mut views = vec![];
        let (mut size, mut samples, mut surface) = ([0; 2], 1, None);
        let mut attached: Vec<Vec<vk::ImageView>> = vec![];
        let mut color = |view: ColorView, all: &mut Vec<Vec<vk::ImageView>>| -> Result<_> {
            Ok(match view {
                ColorView::Surface(s) => {
                    let screen = self.screens.get(s)?;
                    surface = Some((s, screen.info.chain));
                    all.push(screen.views.iter().map(|v| v.raw).collect());
                    (screen.info.format, screen.info.size, 1)
                }
                ColorView::Texture {
                    texture,
                    mip,
                    layer,
                } => {
                    let t = self.textures.get(texture)?;
                    let view = look_at(
                        &self.gpu,
                        t.image.raw,
                        t.desc.format,
                        &one(mip, layer),
                        name,
                    )?;
                    all.push(vec![view.raw]);
                    views.push(view);
                    (t.desc.format, t.desc.mip_size(mip), t.desc.samples)
                }
            })
        };
        let kept = Ops {
            load: vk::AttachmentLoadOp::LOAD,
            store: vk::AttachmentStoreOp::STORE,
        };
        let mut colors = vec![];
        for &view in desc.colors {
            let (format, of, n) = color(view, &mut attached)?;
            (size, samples) = (of, n);
            colors.push((format, kept))
        }
        let mut resolved = vec![];
        for view in desc.resolves.iter().flatten() {
            color(*view, &mut resolved)?;
        }
        let mut depth = None;
        if let Some(view) = desc.depth {
            let t = self.textures.get(view.texture)?;
            (size, samples) = (t.desc.size, t.desc.samples);
            let made = look_at(
                &self.gpu,
                t.image.raw,
                t.desc.format,
                &one(0, view.layer),
                name,
            )?;
            attached.push(vec![made.raw]);
            views.push(made);
            depth = Some((t.desc.format, kept, false))
        }
        let (mut inputs, mut shared) = (vec![], None);
        for (i, input) in desc.inputs.iter().enumerate() {
            let Some(texture) = *input else {
                inputs.push(None);
                continue;
            };
            let t = self.textures.get(texture)?;
            inputs.push(Some(t.desc.format));
            if desc.depth == Some(DepthView { texture, layer: 0 }) && shared.is_none() {
                shared = Some(i);
                continue;
            }
            let made = look_at(&self.gpu, t.image.raw, t.desc.format, &one(0, 0), name)?;
            attached.push(vec![made.raw]);
            views.push(made)
        }
        attached.append(&mut resolved);
        if let Some(depth) = &mut depth {
            depth.2 = shared.is_some()
        }
        let key = Key {
            samples,
            colors,
            resolves: desc.resolves.iter().map(|r| r.is_some()).collect(),
            depth,
            inputs,
            shared,
        };
        let pass = self.gpu.pass(&key)?;
        let bare = attached.iter().any(|a| a.is_empty());
        let most = attached.iter().map(|a| a.len()).max().unwrap_or(1);
        let count = if bare { 0 } else { most };
        let mut frames = vec![];
        for i in 0..count {
            let all: Vec<_> = attached.iter().map(|a| a[i % a.len()]).collect();
            let info = vk::FramebufferCreateInfo::default()
                .render_pass(pass)
                .attachments(&all)
                .width(size[0])
                .height(size[1])
                .layers(1);
            // SAFETY: The structure outlives the call.
            let made = unsafe { self.gpu.device.create_framebuffer(&info, None) };
            frames.push(Frame::new(&self.gpu, name, made)?)
        }
        self.created.targets += 1;
        Ok(self.targets.insert(TargetEntry {
            key,
            size,
            frames,
            surface,
            _views: views,
        }))
    }
    fn create_group_layout(&mut self, desc: &GroupLayoutDesc) -> Result<GroupLayout> {
        desc.check(&self.gpu.known.support)?;
        let layout = pipeline::layout(&self.gpu, desc)?;
        self.created.layouts += 1;
        Ok(self.layouts.insert(layout))
    }
    fn create_group(&mut self, desc: &GroupDesc) -> Result<Group> {
        let layout = self.layouts.get(desc.layout)?;
        let raw = layout.set.raw;
        let slots: Vec<Slot> = layout
            .slots
            .iter()
            .filter(|s| s.binding.class() != Class::S)
            .copied()
            .collect();
        let mut views = vec![];
        let (mut buffers, mut images) = (vec![], vec![]);
        for slot in &slots {
            let name = || format!("{:?}{}", slot.binding.class(), slot.register);
            let bound = desc.bound.iter().find(|b| {
                (b.register, b.resource.class()) == (slot.register, slot.binding.class())
            });
            let place = |why: &str| Error::invalid(format!("{} {}: {why}", desc.name, name()));
            match (slot.binding, bound.map(|b| b.resource)) {
                (Binding::Constant { .. }, Some(Resource::Constant(r)))
                | (Binding::Storage { .. }, Some(Resource::Storage(r)))
                | (Binding::StorageWrite { .. }, Some(Resource::StorageWrite(r))) => {
                    let room = self.buffers.get(r.buffer).map_err(|e| e.at(desc.name))?;
                    let part = vk::DescriptorBufferInfo {
                        buffer: room.raw,
                        offset: r.offset,
                        range: r.size,
                    };
                    buffers.push((slot, [part]))
                }
                (
                    Binding::Sampled { .. } | Binding::PixelInput { .. },
                    Some(Resource::Texture(v)),
                )
                | (Binding::TextureWrite { .. }, Some(Resource::TextureWrite(v))) => {
                    let t = self.textures.get(v.texture).map_err(|e| e.at(desc.name))?;
                    let f = t.desc.format;
                    let part = ViewPart {
                        dimension: v.dimension,
                        mips: v.mips,
                        layers: v.layers,
                    };
                    let view = look_at(&self.gpu, t.image.raw, f, &part, desc.name)?;
                    let access = match slot.binding {
                        Binding::TextureWrite { .. } => Access::STORAGE_WRITE,
                        _ => Access::SAMPLED_FRAGMENT,
                    };
                    let part = vk::DescriptorImageInfo {
                        sampler: vk::Sampler::null(),
                        image_view: view.raw,
                        image_layout: barrier::layout(access, f.is_depth()),
                    };
                    images.push((slot, [part]));
                    views.push(view)
                }
                (_, None) => return Err(place("nothing is bound")),
                _ => return Err(place("it has another kind")),
            }
        }
        let (set, pool) = self.set(raw, desc.name)?;
        let write = |slot: &Slot| {
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(pipeline::number(slot))
                .descriptor_type(pipeline::kind(&slot.binding))
        };
        let writes: Vec<_> = buffers
            .iter()
            .map(|(slot, part)| write(slot).buffer_info(part))
            .chain(
                images
                    .iter()
                    .map(|(slot, part)| write(slot).image_info(part)),
            )
            .collect();
        // SAFETY: The set is new, so nothing uses it. What it names is alive.
        unsafe { self.gpu.device.update_descriptor_sets(&writes, &[]) }
        self.gpu.count();
        self.created.groups += 1;
        Ok(self.groups.insert(GroupEntry {
            set,
            pool,
            _views: views,
        }))
    }
    fn create_signature(&mut self, desc: &SignatureDesc) -> Result<Signature> {
        desc.data.check(&self.gpu.known.support)?;
        let mut groups = [None; GROUPS];
        for (to, layout) in groups.iter_mut().zip(desc.groups) {
            if let Some(layout) = layout {
                *to = Some(self.layouts.get(layout)?)
            }
        }
        let own = (&self.empty, &self.range);
        let root = pipeline::root(&self.gpu, desc.name, groups, own, desc.data)?;
        self.created.signatures += 1;
        Ok(self.signatures.insert(root))
    }
    fn create_pipelines(&mut self, descs: &[PipelineDesc]) -> Result<Vec<Pipeline>> {
        for desc in descs {
            desc.check_shaders(&self.gpu.known.support)?
        }
        if self.sealed {
            for d in descs {
                late_pipeline(d.name, &mut self.created)?
            }
        }
        let roots = descs
            .iter()
            .map(|d| Ok(self.signatures.get(d.signature)?.layout.raw))
            .collect::<Result<Vec<_>>>()?;
        let work: Vec<_> = descs.iter().zip(&roots).collect();
        let threads = thread::available_parallelism().map_or(1, |n| n.get());
        let gpu = &self.gpu;
        let made = thread::scope(|s| {
            let parts: Vec<_> = work
                .chunks(work.len().div_ceil(threads).max(1))
                .map(|part| {
                    s.spawn(move || {
                        let make = |(d, root): &(&PipelineDesc, &vk::PipelineLayout)| {
                            pipeline::graphics(gpu, **root, d)
                        };
                        part.iter().map(make).collect::<Result<Vec<_>>>()
                    })
                })
                .collect();
            let joined = parts
                .into_iter()
                .map(|p| p.join().expect("a pipeline thread panicked"));
            joined.collect::<Result<Vec<_>>>()
        })?;
        self.created.pipelines += descs.len() as u64;
        let entries = descs.iter().zip(made.into_iter().flatten());
        Ok(entries
            .map(|(d, program)| {
                self.pipelines.insert(PipelineEntry {
                    program,
                    signature: d.signature,
                    streams: d.streams.len(),
                })
            })
            .collect())
    }
    fn create_compute_pipelines(
        &mut self,
        descs: &[ComputePipelineDesc],
    ) -> Result<Vec<ComputePipeline>> {
        for desc in descs {
            desc.check_shaders(&self.gpu.known.support)?
        }
        let mut out = vec![];
        for d in descs {
            if self.sealed {
                late_pipeline(d.name, &mut self.created)?
            }
            let root = self.signatures.get(d.signature)?;
            let program = pipeline::compute(&self.gpu, root.layout.raw, d)?;
            self.created.pipelines += 1;
            out.push(self.computes.insert(ComputeEntry {
                program,
                signature: d.signature,
            }))
        }
        Ok(out)
    }

    fn destroy_buffer(&mut self, buffer: Buffer) -> Result<()> {
        let b = self.buffers.remove(buffer)?;
        self.keep(b);
        Ok(())
    }
    fn destroy_texture(&mut self, texture: Texture) -> Result<()> {
        let t = self.textures.remove(texture)?;
        self.keep(t);
        Ok(())
    }
    fn destroy_target(&mut self, target: Target) -> Result<()> {
        let t = self.targets.remove(target)?;
        self.keep(t);
        Ok(())
    }
    fn destroy_group(&mut self, group: Group) -> Result<()> {
        let g = self.groups.remove(group)?;
        self.forget(Garbage::Group(g));
        Ok(())
    }

    fn loader(&self) -> Result<Loader> {
        Ok(Loader::new(self.gpu.clone(), self.bin.clone()))
    }
    fn ready(&self, loaded: &Batch) -> Result<bool> {
        loaded.copied.as_ref().map_or(Ok(true), |c| c.ticket.done())
    }
    fn adopt(&mut self, mut loaded: Batch) -> Result<Adopted> {
        if !loaded.comes_from(&self.bin) {
            return Err(Error::Stale("a batch of another device".into()));
        }
        let g = &self.gpu;
        let handover = loaded.handover(g.copies.family, g.draws.family);
        if let Some(copied) = loaded.copied.take() {
            self.arrivals.push(Arrival { copied, handover })
        }
        let mut out = Adopted::default();
        for b in std::mem::take(&mut loaded.buffers) {
            self.created.buffers += 1;
            out.buffers.push(self.buffers.insert(b.room))
        }
        for t in std::mem::take(&mut loaded.textures) {
            out.textures.push(self.picture(t.image, &t.desc))
        }
        Ok(out)
    }

    fn seal(&mut self) {
        self.sealed = true
    }
    fn created(&self) -> Created {
        self.created
    }

    fn surface(&self, surface: Surface) -> Result<SurfaceInfo> {
        Ok(self.screens.get(surface)?.info)
    }
    fn resize_surface(&mut self, surface: Surface, size: [u32; 2]) -> Result<()> {
        self.fit(surface, size)
    }
    fn destroy_surface(&mut self, surface: Surface) -> Result<()> {
        self.close(surface)
    }

    fn record(&mut self) -> Result<Recording<'_>> {
        let turn = (self.last + 1) as usize % IN_FLIGHT;
        self.wait_for(self.turns[turn].submission)?;
        self.harvest()?;
        self.collect()?;
        self.forget_readings();
        let t = &mut self.turns[turn];
        lock(&t.arena).reset();
        t.next.store(2, Ordering::Relaxed);
        t.spans.clear();
        for screen in self.screens.values() {
            screen.acquired.store(false, Ordering::Relaxed)
        }
        self.recordings += 1;
        Ok(Recording::new(self, turn))
    }
    fn wait(&mut self, submission: Submission) -> Result<()> {
        if submission.0 > self.last {
            return Err(Error::invalid(
                "a wait for a submission that never happened",
            ));
        }
        self.wait_for(submission.0)
    }
    fn done(&mut self) -> Result<Submission> {
        Ok(Submission(self.completed()?))
    }
    fn wait_idle(&mut self) -> Result<()> {
        self.wait_for(self.last)?;
        self.collect()
    }

    fn read(&mut self, readback: Readback) -> Result<Option<Vec<u8>>> {
        let done = self.completed()?;
        let mut readings = lock(&self.readings);
        let Some(submission) = readings.get(readback)?.submission else {
            return Err(Error::invalid("the recording is not submitted yet"));
        };
        if submission > done {
            return Ok(None);
        }
        let r = readings.remove(readback)?;
        let out = r.room.bytes(r.size);
        lock(&self.spare).push(r.room);
        Ok(Some(out))
    }
    fn timings(&mut self) -> Result<Option<Timings>> {
        self.harvest()?;
        Ok(self.timings.pop_front())
    }
}

impl Vulkan {
    pub(crate) fn reading(&self, size: u64) -> Result<Room> {
        let mut spare = lock(&self.spare);
        let fits = |r: &Room| r.size >= size && r.size <= size.saturating_mul(2);
        if let Some(at) = spare.iter().position(fits) {
            return Ok(spare.swap_remove(at));
        }
        let usage = vk::BufferUsageFlags::TRANSFER_DST;
        Room::new(&self.gpu, "readback", size, usage, Side::Readback)
    }
    pub(crate) fn forget_readings(&mut self) {
        let mut readings = lock(&self.readings);
        for r in lock(&self.fresh).drain(..) {
            if readings.get(r).is_ok_and(|r| r.submission.is_none()) {
                let _ = readings.remove(r);
            }
        }
    }
}
