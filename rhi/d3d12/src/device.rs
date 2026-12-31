use super::{
    Shared,
    barrier::{Batch as Barriers12, OldBatch, Part, states},
    fault,
    format::{Formats, formats},
    loader::{Batch, Loader, nameless, planes},
    marks::Marks,
    memory::{Arena, Core, Descriptors, lock},
    pipeline::{self, Root},
    record::{List, Recording},
    screen::Screen,
    support::{Tiers, support, tiers},
};
use crate::{
    Options, Validation,
    platform::{IN_FLIGHT, Platform},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    thread,
};
use taktvale_gpu::*;
use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::{Direct3D::*, Direct3D12::*, Dxgi::*},
    },
    core::Interface,
};

const VIEWS: u32 = 1 << 14;
const TARGETS: u32 = 1 << 10;
const STAMPS: u32 = 512;
const LISTS: usize = 6;

/// What a device may use of the runtime and the GPU. The older ones are there to
/// be tested where a newer one runs.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Runtime {
    /// Everything that the device reports.
    #[default]
    Newest,
    /// Resource states in place of enhanced barriers.
    States,
    /// No render passes, but enhanced barriers.
    Passless,
    /// As `States`, without render passes and with heaps of tier 1.
    Oldest,
}

#[derive(Clone, Default, Debug)]
pub struct Config {
    pub options: Options,
    pub runtime: Runtime,
    pub within: Option<Support>,
}

/// Which adapter and driver a device uses.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Identity {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub driver: String,
    pub software: bool,
    pub validation: Validation,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct VideoMemory {
    pub used: u64,
    pub budget: u64,
}

pub(super) struct Block {
    pub resource: Shared<ID3D12Resource>,
    pub size: u64,
    pub address: u64,
}
pub(super) struct Picture {
    pub resource: Shared<ID3D12Resource>,
    pub desc: TextureDesc<'static>,
    pub formats: Formats,
    pub last: Vec<D3D12_RESOURCE_STATES>,
    _heap: Option<Arc<Shared<ID3D12Heap>>>,
}
impl Picture {
    fn new(
        resource: ID3D12Resource,
        desc: &TextureDesc,
        state: D3D12_RESOURCE_STATES,
    ) -> Result<Self> {
        let formats = formats(desc.format).ok_or_else(|| Error::unsupported(desc.name))?;
        Ok(Self {
            resource: Shared(resource),
            desc: nameless(desc),
            formats,
            last: vec![state; (desc.mips * desc.layers) as usize],
            _heap: None,
        })
    }
}
pub(super) struct GroupEntry {
    start: u32,
    count: u32,
    pub table: D3D12_GPU_DESCRIPTOR_HANDLE,
}
pub(super) struct PipelineEntry {
    pub state: Shared<ID3D12PipelineState>,
    pub signature: Signature,
    pub strides: Vec<u32>,
    pub topology: D3D_PRIMITIVE_TOPOLOGY,
}
pub(super) struct ComputeEntry {
    pub state: Shared<ID3D12PipelineState>,
    pub signature: Signature,
}
pub(super) struct ColorEntry {
    pub view: ColorView,
    pub resolve: Option<ColorView>,
    pub place: u32,
}
pub(super) struct TargetEntry {
    pub colors: Vec<ColorEntry>,
    pub depth: Option<(DepthView, u32)>,
    pub size: [u32; 2],
    pub surface: Option<(Surface, u32)>,
}
pub(super) struct Reading {
    pub resource: Shared<ID3D12Resource>,
    pub submission: Option<u64>,
    pub row: u32,
    pub pitch: u32,
    pub rows: u32,
}

pub(super) struct Slot12 {
    pub submission: u64,
    pub lists: Mutex<Vec<List>>,
    pub arena: Mutex<Arena>,
    pub stamps: Shared<ID3D12QueryHeap>,
    pub ticks: Shared<ID3D12Resource>,
    pub next: AtomicU32,
    pub spans: Vec<(u16, u32, u32)>,
    pub pending: bool,
}

enum Garbage {
    Memory {
        _keep: (Shared<ID3D12Resource>, Option<Arc<Shared<ID3D12Heap>>>),
    },
    Views(u32, u32),
    Colors(u32, u32),
    Depths(u32, u32),
}

struct Arrival {
    resource: Shared<ID3D12Resource>,
    desc: TextureDesc<'static>,
    mips: Vec<u32>,
    after: Access,
}

pub struct Direct3d12 {
    pub(super) core: Arc<Core>,
    offered: Tiers,
    pub(super) tiers: Tiers,
    id: DeviceId,
    pub(super) queue: Shared<ID3D12CommandQueue>,
    pub(super) fence: Shared<ID3D12Fence>,
    pub(super) last: u64,
    pub(super) recordings: u64,
    pub(super) slots: Vec<Slot12>,
    pub(super) views: Descriptors,
    pub(super) colors: Descriptors,
    pub(super) depths: Descriptors,
    pub(super) buffers: Pool<BufferKind, Block>,
    pub(super) textures: Pool<TextureKind, Picture>,
    layouts: Pool<GroupLayoutKind, Vec<Slot>>,
    pub(super) groups: Pool<GroupKind, GroupEntry>,
    pub(super) signatures: Pool<SignatureKind, Root>,
    pub(super) pipelines: Pool<PipelineKind, PipelineEntry>,
    pub(super) computes: Pool<ComputePipelineKind, ComputeEntry>,
    pub(super) targets: Pool<TargetKind, TargetEntry>,
    pub(super) screens: Pool<SurfaceKind, Screen>,
    pub(super) readings: Mutex<Pool<ReadbackKind, Reading>>,
    pub(super) fresh: Mutex<Vec<Readback>>,
    pub(super) indirect: [Shared<ID3D12CommandSignature>; 3],
    adopted: u64,
    garbage: Vec<(u64, u64, Garbage)>,
    arrivals: Vec<Arrival>,
    timings: VecDeque<Timings>,
    frequency: f64,
    created: Created,
    sealed: bool,
}

impl Direct3d12 {
    pub fn open(config: Config) -> Result<Self> {
        let platform =
            Platform::open(config.options).map_err(|e| Error::unsupported(format!("{e:#}")))?;
        let device = platform.device.clone();
        let offered = tiers(&device)?;
        let tiers = offered.within(config.runtime);
        let memory = {
            // SAFETY: Returns a description by value.
            let desc = unsafe { platform.adapter.GetDesc3() }.map_err(|e| fault("adapter", e))?;
            desc.DedicatedVideoMemory as u64
        };
        let mut support = support(&device, memory)?;
        if let Some(limit) = &config.within {
            support = support.both(limit);
            support.check()?
        }
        let modern = match device.cast::<ID3D12Device10>() {
            Ok(d) if tiers.enhanced_barriers => Some(Shared(d)),
            _ => None,
        };
        let queue = |kind| -> Result<ID3D12CommandQueue> {
            let desc = D3D12_COMMAND_QUEUE_DESC {
                Type: kind,
                ..Default::default()
            };
            // SAFETY: The description outlives the call.
            unsafe { device.CreateCommandQueue(&desc) }.map_err(|e| fault("queue", e))
        };
        let fence = || -> Result<ID3D12Fence> {
            // SAFETY: Creates an object.
            unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map_err(|e| fault("fence", e))
        };
        let (direct, copies) = (
            queue(D3D12_COMMAND_LIST_TYPE_DIRECT)?,
            queue(D3D12_COMMAND_LIST_TYPE_COPY)?,
        );
        let marks = Marks::open(&device);
        let core = Arc::new(Core {
            platform: Shared(platform),
            device: Shared(device.clone()),
            modern,
            support,
            copies: Shared(copies),
            copied: Shared(fence()?),
            last_copy: Mutex::new(0),
            dropped: Mutex::default(),
            sheets: Mutex::default(),
            made: if marks.is_some() { 6 } else { 4 }.into(),
            marks,
        });
        let signature = |kind, bytes: u64| -> Result<Shared<ID3D12CommandSignature>> {
            let argument = D3D12_INDIRECT_ARGUMENT_DESC {
                Type: kind,
                ..Default::default()
            };
            let desc = D3D12_COMMAND_SIGNATURE_DESC {
                ByteStride: bytes as u32,
                NumArgumentDescs: 1,
                pArgumentDescs: &argument,
                NodeMask: 0,
            };
            let mut out = None::<ID3D12CommandSignature>;
            core.count();
            // SAFETY: The description outlives the call, which writes `out`.
            unsafe { device.CreateCommandSignature(&desc, None::<&ID3D12RootSignature>, &mut out) }
                .map_err(|e| core.fault("indirect draws", e))?;
            Ok(Shared(
                out.ok_or_else(|| Error::invalid("no command signature"))?,
            ))
        };
        let indirect = [
            signature(D3D12_INDIRECT_ARGUMENT_TYPE_DRAW, DrawArgs::BYTES)?,
            signature(
                D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED,
                DrawIndexedArgs::BYTES,
            )?,
            signature(D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, 12)?,
        ];
        let mut slots = vec![];
        for _ in 0..IN_FLIGHT {
            let desc = D3D12_QUERY_HEAP_DESC {
                Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                Count: STAMPS,
                NodeMask: 0,
            };
            let mut stamps = None::<ID3D12QueryHeap>;
            core.count();
            // SAFETY: The description outlives the call, which writes `stamps`.
            unsafe { device.CreateQueryHeap(&desc, &mut stamps) }
                .map_err(|e| core.fault("timers", e))?;
            let size = STAMPS as u64 * 8;
            let ticks = core.buffer(
                "ticks",
                size,
                D3D12_HEAP_TYPE_READBACK,
                D3D12_RESOURCE_FLAG_NONE,
            )?;
            let lists = (0..LISTS)
                .map(|_| List::new(&core))
                .collect::<Result<Vec<_>>>()?;
            slots.push(Slot12 {
                submission: 0,
                lists: Mutex::new(lists),
                arena: Mutex::new(Arena::new(&core)?),
                stamps: Shared(stamps.ok_or_else(|| Error::invalid("no query heap"))?),
                ticks: Shared(ticks),
                next: 2.into(),
                spans: vec![],
                pending: false,
            })
        }
        // SAFETY: Returns a number.
        let frequency =
            unsafe { direct.GetTimestampFrequency() }.map_err(|e| core.fault("timers", e))?;
        let id = DeviceId::next();
        Ok(Self {
            offered,
            tiers,
            id,
            queue: Shared(direct),
            fence: Shared(fence()?),
            last: 0,
            recordings: 0,
            slots,
            views: Descriptors::new(&core, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, VIEWS)?,
            colors: Descriptors::new(&core, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, TARGETS)?,
            depths: Descriptors::new(&core, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, TARGETS)?,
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
            indirect,
            adopted: 0,
            garbage: vec![],
            arrivals: vec![],
            timings: VecDeque::new(),
            frequency: frequency as f64,
            created: Created::default(),
            sealed: false,
            core,
        })
    }

    pub fn made(&self) -> u64 {
        self.core.made.load(Ordering::Relaxed)
    }
    /// How often the debug layer warned. An error of it is `Error::Invalid`, a
    /// device that is gone is `Error::Lost`.
    pub fn messages(&self) -> Result<u64> {
        if let Some(why) = self.core.removed() {
            return Err(Error::Lost(why));
        }
        let own = self.core.platform.0.check_messages();
        Ok(own.map_err(|e| Error::Invalid(format!("{e:#}")))? + self.dxgi_messages()?)
    }
    pub fn identity(&self) -> Result<Identity> {
        self.core.platform.0.identity()
    }
    pub fn describe(&self) -> String {
        let (has, uses) = (self.offered, self.tiers);
        format!(
            "enhanced barriers {} used {}, render passes {} used {} tier {}, mixed heaps {} used {}, pass marks {}",
            has.enhanced_barriers,
            self.core.modern.is_some(),
            has.render_passes,
            uses.render_passes,
            has.pass_tier,
            has.mixed_heaps,
            uses.mixed_heaps,
            self.core.marks.is_some()
        )
    }
    pub fn video_memory(&self) -> Result<VideoMemory> {
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        let group = DXGI_MEMORY_SEGMENT_GROUP_LOCAL;
        // SAFETY: The call writes `info`.
        unsafe {
            self.core
                .platform
                .0
                .adapter
                .QueryVideoMemoryInfo(0, group, &mut info)
        }
        .map_err(|e| self.core.fault("video memory", e))?;
        Ok(VideoMemory {
            used: info.CurrentUsage,
            budget: info.Budget,
        })
    }

    pub(super) fn forget_readings(&mut self) {
        let mut readings = lock(&self.readings);
        for r in lock(&self.fresh).drain(..) {
            if readings.get(r).is_ok_and(|r| r.submission.is_none()) {
                let _ = readings.remove(r);
            }
        }
    }

    pub fn shown(&mut self, surface: Surface) -> Result<Vec<u8>> {
        let screen = self.screens.get(surface)?;
        let at = screen
            .shown
            .ok_or_else(|| Error::invalid("nothing was shown offscreen yet"))?;
        let SurfaceInfo { format, size, .. } = screen.info;
        let desc = TextureDesc::flat("surface", format, size, TextureUse::COLOR);
        let image = screen.images[at].clone();
        let recording = taktvale_gpu::Device::record(self)?;
        let mut c = taktvale_gpu::Recording::commands(&recording)?;
        let bytes = c.read_shown(&image.0, &desc)?;
        let done = taktvale_gpu::Commands::finish(c);
        let submission = taktvale_gpu::Recording::submit(recording, [done])?;
        self.wait(submission)?;
        self.read(bytes)?
            .ok_or_else(|| Error::invalid("the picture did not arrive"))
    }

    pub(super) fn completed(&self) -> u64 {
        // SAFETY: Returns a number.
        unsafe { self.fence.0.GetCompletedValue() }
    }
    fn wait_for(&self, value: u64) -> Result<()> {
        if self.completed() < value {
            // SAFETY: Without an event the call returns when the value is reached.
            unsafe { self.fence.0.SetEventOnCompletion(value, HANDLE::default()) }
                .map_err(|e| self.core.fault("wait", e))?
        }
        if self.completed() == u64::MAX {
            let why = self.core.removed();
            return Err(Error::Lost(why.unwrap_or("unknown".into())));
        }
        Ok(())
    }
    fn harvest(&mut self) -> Result<()> {
        let done = self.completed();
        let mut order: Vec<usize> = (0..self.slots.len()).collect();
        order.sort_by_key(|&i| self.slots[i].submission);
        for i in order {
            let s = &mut self.slots[i];
            if !s.pending || s.submission > done {
                continue;
            }
            s.pending = false;
            let count = s.next.load(Ordering::Relaxed).min(STAMPS) as usize;
            let mut ticks = vec![0u64; count];
            let mut at = std::ptr::null_mut();
            let range = D3D12_RANGE {
                Begin: 0,
                End: count * 8,
            };
            // SAFETY: The submission that wrote the numbers is done, and the
            // buffer holds `STAMPS` of them.
            unsafe {
                s.ticks
                    .0
                    .Map(0, Some(&range), Some(&mut at))
                    .map_err(|e| self.core.fault("timers", e))?;
                std::ptr::copy_nonoverlapping(at.cast::<u64>(), ticks.as_mut_ptr(), count);
                s.ticks.0.Unmap(0, Some(&D3D12_RANGE::default()))
            }
            let span = |a: u32, b: u32| {
                (ticks[b as usize].saturating_sub(ticks[a as usize]) as f64 / self.frequency * 1e3)
                    as f32
            };
            let mut spans: Vec<(u16, f32)> = vec![];
            for &(timer, a, b) in &s.spans {
                match spans.iter_mut().find(|s| s.0 == timer) {
                    Some(s) => s.1 += span(a, b),
                    None => spans.push((timer, span(a, b))),
                }
            }
            let submission = Submission(s.submission);
            self.timings.push_back(Timings {
                submission,
                total: span(0, 1),
                spans,
            })
        }
        while self.timings.len() > 64 {
            self.timings.pop_front();
        }
        Ok(())
    }
    fn collect(&mut self) {
        let (done, copied) = (self.completed(), self.core.copies_done());
        let idle = |g: &mut (u64, u64, Garbage)| g.0 <= done && g.1 <= copied;
        for (.., g) in self.garbage.extract_if(.., idle) {
            match g {
                Garbage::Memory { .. } => {}
                Garbage::Views(at, n) => self.views.places.give(at, n),
                Garbage::Colors(at, n) => self.colors.places.give(at, n),
                Garbage::Depths(at, n) => self.depths.places.give(at, n),
            }
        }
        lock(&self.core.dropped).retain(|d| d.0 > copied);
        let mut spare = true;
        lock(&self.core.sheets).retain(|s| s.value > copied || std::mem::take(&mut spare))
    }
    fn forget(&mut self, g: Garbage) {
        self.garbage.push((self.last, self.adopted, g))
    }
    fn picture(
        &mut self,
        resource: ID3D12Resource,
        desc: &TextureDesc,
        state: D3D12_RESOURCE_STATES,
    ) -> Result<Texture> {
        self.created.textures += 1;
        Ok(self.textures.insert(Picture::new(resource, desc, state)?))
    }

    pub(super) fn prologue(
        &mut self,
        list: &List,
        buffers: &[(Buffer, D3D12_RESOURCE_STATES)],
    ) -> Result<()> {
        let (mut new, mut old) = (Barriers12::default(), OldBatch::default());
        for a in self.arrivals.drain(..) {
            let whole = a.mips.len() == a.desc.mips as usize;
            let parts = if whole {
                vec![(0, a.desc.mips)]
            } else {
                a.mips.iter().map(|m| (*m, 1)).collect()
            };
            for mips in parts {
                let part = Part {
                    mips,
                    layers: (0, a.desc.layers),
                };
                let known = formats(a.desc.format).unwrap();
                new.common(&a.resource.0, planes(&a.desc), part, a.after);
                old.texture(
                    &a.resource.0,
                    (&a.desc, known),
                    part,
                    D3D12_RESOURCE_STATE_COMMON,
                    states(a.after),
                )
            }
        }
        for (buffer, state) in buffers {
            let resource = &self.buffers.get(*buffer)?.resource.0;
            old.change(resource, 0, D3D12_RESOURCE_STATE_COMMON, *state)
        }
        match &list.modern {
            Some(l) => new.record(&l.0),
            None => old.record(&list.list.0),
        }
        Ok(())
    }
}

impl Device for Direct3d12 {
    type Recording<'a> = Recording<'a>;
    type Loader = Loader;
    type Loaded = Batch;

    fn id(&self) -> DeviceId {
        self.id
    }
    fn support(&self) -> &Support {
        &self.core.support
    }

    fn create_buffer(&mut self, desc: &BufferDesc) -> Result<Buffer> {
        let resource = self.core.device_buffer(desc)?;
        self.created.buffers += 1;
        Ok(self.buffers.insert(block(resource, desc.size)))
    }
    fn create_texture(&mut self, desc: &TextureDesc) -> Result<Texture> {
        desc.check(&self.core.support)?;
        let resource = self.core.texture(desc, false)?;
        self.picture(resource, desc, D3D12_RESOURCE_STATE_COMMON)
    }
    fn create_transients(&mut self, descs: &[TransientDesc]) -> Result<Vec<Transient>> {
        self.collect();
        let drawn = |d: &TextureDesc| d.uses.intersects(TextureUse::COLOR | TextureUse::DEPTH);
        let mut footprints = vec![];
        for d in descs {
            d.texture.check(&self.core.support)?;
            let desc = super::memory::resource_desc(&d.texture)?;
            // SAFETY: Reads one description and returns two numbers.
            let info = unsafe { self.core.device.0.GetResourceAllocationInfo(0, &[desc]) };
            let kind = u32::from(!self.tiers.mixed_heaps && !drawn(&d.texture));
            footprints.push(Footprint {
                size: info.SizeInBytes,
                align: info.Alignment,
                class: kind + 2 * u32::from(d.texture.samples > 1),
                span: d.span,
            })
        }
        let placement = place(&footprints);
        let mut heaps = vec![];
        for &(class, size) in &placement.sizes {
            let flags = match (self.tiers.mixed_heaps, class & 1) {
                (true, _) => D3D12_HEAP_FLAG_ALLOW_ALL_BUFFERS_AND_TEXTURES,
                (false, 0) => D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
                (false, _) => D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
            };
            let align = if class > 1 {
                D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT
            } else {
                D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT
            } as u64;
            let size = size.next_multiple_of(align);
            let heap = match self.core.heap(size, align, flags) {
                Err(Error::OutOfMemory(_)) => {
                    self.wait_idle()?;
                    self.core.heap(size, align, flags)
                }
                made => made,
            };
            heaps.push((class, Arc::new(Shared(heap?))))
        }
        let mut out = vec![];
        for (i, d) in descs.iter().enumerate() {
            let heap = &heaps.iter().find(|h| h.0 == footprints[i].class).unwrap().1;
            let resource = self
                .core
                .placed(&d.texture, &heap.0, placement.offsets[i])?;
            let mut picture = Picture::new(resource, &d.texture, D3D12_RESOURCE_STATE_COMMON)?;
            picture._heap = Some(heap.clone());
            self.created.textures += 1;
            out.push(Transient {
                texture: self.textures.insert(picture),
                shares: placement.shares[i].clone(),
            })
        }
        Ok(out)
    }
    fn create_target(&mut self, desc: &TargetDesc) -> Result<Target> {
        let device = self.core.device.0.clone();
        let (mut size, mut surface) = ([0; 2], None);
        let mut colors = vec![];
        for (i, &view) in desc.colors.iter().enumerate() {
            let place = match view {
                ColorView::Surface(s) => {
                    let screen = self.screens.get(s)?;
                    (size, surface) = (screen.info.size, Some((s, screen.info.chain)));
                    u32::MAX
                }
                ColorView::Texture {
                    texture,
                    mip,
                    layer,
                } => {
                    let t = self.textures.get(texture)?;
                    size = t.desc.mip_size(mip);
                    let mut rtv = D3D12_RENDER_TARGET_VIEW_DESC {
                        Format: t.formats.target,
                        ..Default::default()
                    };
                    if t.desc.samples > 1 {
                        rtv.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS
                    } else {
                        rtv.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
                        rtv.Anonymous.Texture2DArray = D3D12_TEX2D_ARRAY_RTV {
                            MipSlice: mip,
                            FirstArraySlice: layer,
                            ArraySize: 1,
                            PlaneSlice: 0,
                        }
                    }
                    let at = self.colors.places.take(1)?;
                    // SAFETY: The descriptor belongs to this target alone.
                    unsafe {
                        device.CreateRenderTargetView(
                            &t.resource.0,
                            Some(&rtv),
                            self.colors.cpu(at),
                        )
                    }
                    at
                }
            };
            let resolve = desc.resolves.get(i).copied().flatten();
            colors.push(ColorEntry {
                view,
                resolve,
                place,
            })
        }
        let mut depth = None;
        if let Some(view) = desc.depth {
            let t = self.textures.get(view.texture)?;
            size = t.desc.size;
            let at = self.depths.places.take(2)?;
            for (i, flags) in [D3D12_DSV_FLAG_NONE, D3D12_DSV_FLAG_READ_ONLY_DEPTH]
                .into_iter()
                .enumerate()
            {
                let mut dsv = D3D12_DEPTH_STENCIL_VIEW_DESC {
                    Format: t.formats.target,
                    Flags: flags,
                    ..Default::default()
                };
                if t.formats.planes > 1 && i == 1 {
                    dsv.Flags |= D3D12_DSV_FLAG_READ_ONLY_STENCIL
                }
                if t.desc.samples > 1 {
                    dsv.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DMS
                } else {
                    dsv.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY;
                    dsv.Anonymous.Texture2DArray = D3D12_TEX2D_ARRAY_DSV {
                        MipSlice: 0,
                        FirstArraySlice: view.layer,
                        ArraySize: 1,
                    }
                }
                // SAFETY: The descriptor belongs to this target alone.
                unsafe {
                    device.CreateDepthStencilView(
                        &t.resource.0,
                        Some(&dsv),
                        self.depths.cpu(at + i as u32),
                    )
                }
            }
            depth = Some((view, at))
        }
        self.created.targets += 1;
        Ok(self.targets.insert(TargetEntry {
            colors,
            depth,
            size,
            surface,
        }))
    }
    fn create_group_layout(&mut self, desc: &GroupLayoutDesc) -> Result<GroupLayout> {
        desc.check(&self.core.support)?;
        self.created.layouts += 1;
        Ok(self.layouts.insert(desc.slots.to_vec()))
    }
    fn create_group(&mut self, desc: &GroupDesc) -> Result<Group> {
        let slots = self.layouts.get(desc.layout)?;
        let slots: Vec<Slot> = slots
            .iter()
            .filter(|s| s.binding.class() != Class::S)
            .copied()
            .collect();
        let count = slots.len() as u32;
        let start = self.views.places.take(count)?;
        for (i, slot) in slots.iter().enumerate() {
            let bound = desc.bound.iter().find(|b| {
                (b.register, b.resource.class()) == (slot.register, slot.binding.class())
            });
            let bound = bound.ok_or_else(|| {
                Error::invalid(format!(
                    "{}: nothing for {:?}{}",
                    desc.name,
                    slot.binding.class(),
                    slot.register
                ))
            })?;
            self.view(slot, &bound.resource, self.views.cpu(start + i as u32))
                .map_err(|e| e.at(desc.name))?
        }
        self.created.groups += 1;
        let table = self.views.gpu(start);
        Ok(self.groups.insert(GroupEntry {
            start,
            count,
            table,
        }))
    }
    fn create_signature(&mut self, desc: &SignatureDesc) -> Result<Signature> {
        desc.data.check(&self.core.support)?;
        let mut groups = [None; GROUPS];
        for (to, layout) in groups.iter_mut().zip(desc.groups) {
            if let Some(layout) = layout {
                *to = Some(&self.layouts.get(layout)?[..])
            }
        }
        let root = pipeline::root(&self.core, desc.name, groups, desc.data)?;
        self.created.signatures += 1;
        Ok(self.signatures.insert(root))
    }
    fn create_pipelines(&mut self, descs: &[PipelineDesc]) -> Result<Vec<Pipeline>> {
        for desc in descs {
            desc.check_shaders(&self.core.support)?
        }
        if self.sealed {
            for d in descs {
                late_pipeline(d.name, &mut self.created)?
            }
        }
        let roots = descs
            .iter()
            .map(|d| Ok(self.signatures.get(d.signature)?.signature.clone()))
            .collect::<Result<Vec<_>>>()?;
        let work: Vec<_> = descs.iter().zip(&roots).collect();
        let threads = thread::available_parallelism().map_or(1, |n| n.get());
        let next = AtomicUsize::new(0);
        let (core, work, next) = (&*self.core, &work, &next);
        let make = move || {
            let mut own = vec![];
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((d, root)) = work.get(i) else {
                    return own;
                };
                own.push((i, pipeline::graphics(core, &root.0, d).map(Shared)))
            }
        };
        let mut made = thread::scope(|s| {
            let workers = (0..threads.min(work.len())).map(|_| s.spawn(make));
            let workers: Vec<_> = workers.collect();
            let joined = workers
                .into_iter()
                .flat_map(|w| w.join().expect("a pipeline thread panicked"));
            joined.collect::<Vec<_>>()
        });
        made.sort_by_key(|m| m.0);
        let made: Result<Vec<_>> = made.into_iter().map(|m| m.1).collect();
        let entries = descs.iter().zip(made?);
        self.created.pipelines += descs.len() as u64;
        Ok(entries
            .map(|(d, state)| {
                self.pipelines.insert(PipelineEntry {
                    state,
                    signature: d.signature,
                    strides: d.streams.iter().map(|s| s.stride).collect(),
                    topology: match d.topology {
                        Topology::Triangles => D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
                        Topology::TriangleStrip => D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
                    },
                })
            })
            .collect())
    }
    fn create_compute_pipelines(
        &mut self,
        descs: &[ComputePipelineDesc],
    ) -> Result<Vec<ComputePipeline>> {
        for desc in descs {
            desc.check_shaders(&self.core.support)?
        }
        let mut out = vec![];
        for d in descs {
            if self.sealed {
                late_pipeline(d.name, &mut self.created)?
            }
            let root = self.signatures.get(d.signature)?;
            let state = Shared(pipeline::compute(&self.core, &root.signature.0, d)?);
            self.created.pipelines += 1;
            out.push(self.computes.insert(ComputeEntry {
                state,
                signature: d.signature,
            }))
        }
        Ok(out)
    }

    fn destroy_buffer(&mut self, buffer: Buffer) -> Result<()> {
        let b = self.buffers.remove(buffer)?;
        self.forget(Garbage::Memory {
            _keep: (b.resource, None),
        });
        Ok(())
    }
    fn destroy_texture(&mut self, texture: Texture) -> Result<()> {
        let t = self.textures.remove(texture)?;
        self.forget(Garbage::Memory {
            _keep: (t.resource, t._heap),
        });
        Ok(())
    }
    fn destroy_target(&mut self, target: Target) -> Result<()> {
        let t = self.targets.remove(target)?;
        for c in t.colors {
            if c.place != u32::MAX {
                self.forget(Garbage::Colors(c.place, 1))
            }
        }
        if let Some((_, at)) = t.depth {
            self.forget(Garbage::Depths(at, 2))
        }
        Ok(())
    }
    fn destroy_group(&mut self, group: Group) -> Result<()> {
        let g = self.groups.remove(group)?;
        self.forget(Garbage::Views(g.start, g.count));
        Ok(())
    }

    fn loader(&self) -> Result<Loader> {
        Ok(Loader::new(self.core.clone()))
    }
    fn ready(&self, loaded: &Batch) -> Result<bool> {
        Ok(self.core.copies_done() >= loaded.value)
    }
    fn adopt(&mut self, mut loaded: Batch) -> Result<Adopted> {
        if !Arc::ptr_eq(&loaded.core, &self.core) {
            return Err(Error::Stale("a batch of another device".into()));
        }
        // SAFETY: The GPU waits, not this thread.
        unsafe { self.queue.0.Wait(&self.core.copied.0, loaded.value) }
            .map_err(|e| self.core.fault("adopt", e))?;
        self.adopted = self.adopted.max(loaded.value);
        let mut out = Adopted::default();
        for b in loaded.buffers.drain(..) {
            self.created.buffers += 1;
            out.buffers
                .push(self.buffers.insert(block(b.resource.0, b.size)))
        }
        for t in std::mem::take(&mut loaded.textures) {
            let mips: Vec<u32> = t.filled().collect();
            let mut picture =
                Picture::new(t.resource.0.clone(), &t.desc, D3D12_RESOURCE_STATE_COMMON)?;
            for (i, state) in picture.last.iter_mut().enumerate() {
                if mips.contains(&(i as u32 % t.desc.mips)) {
                    *state = states(t.after)
                }
            }
            self.created.textures += 1;
            out.textures.push(self.textures.insert(picture));
            self.arrivals.push(Arrival {
                resource: t.resource,
                desc: t.desc,
                mips,
                after: t.after,
            })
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
        let slot = (self.last + 1) as usize % IN_FLIGHT;
        self.wait_for(self.slots[slot].submission)?;
        self.harvest()?;
        self.collect();
        self.forget_readings();
        let s = &mut self.slots[slot];
        lock(&s.arena).reset();
        s.next.store(2, Ordering::Relaxed);
        s.spans.clear();
        for screen in self.screens.values() {
            screen.acquired.store(false, Ordering::Relaxed)
        }
        self.recordings += 1;
        Ok(Recording { d: self, slot })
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
        self.wait_for(0)?;
        Ok(Submission(self.completed()))
    }
    fn wait_idle(&mut self) -> Result<()> {
        self.wait_for(self.last)?;
        let copied = self.core.wait_for_copies(self.adopted);
        copied.map_err(|e| self.core.fault("wait", e))?;
        self.collect();
        Ok(())
    }

    fn read(&mut self, readback: Readback) -> Result<Option<Vec<u8>>> {
        let done = self.completed();
        let mut readings = lock(&self.readings);
        match readings.get(readback)?.submission {
            None => return Err(Error::invalid("the recording is not submitted yet")),
            Some(s) if s > done => return Ok(None),
            Some(_) => {}
        }
        let r = readings.remove(readback)?;
        let mut out = Vec::with_capacity(r.row as usize * r.rows as usize);
        let mut at = std::ptr::null_mut();
        // SAFETY: The copy into the buffer is done. The buffer has `rows` rows
        // that are `pitch` bytes apart.
        unsafe {
            r.resource
                .0
                .Map(0, None, Some(&mut at))
                .map_err(|e| self.core.fault("read", e))?;
            for y in 0..r.rows as usize {
                let row = at.cast::<u8>().add(y * r.pitch as usize);
                out.extend_from_slice(std::slice::from_raw_parts(row, r.row as usize))
            }
            r.resource.0.Unmap(0, Some(&D3D12_RANGE::default()))
        }
        Ok(Some(out))
    }
    fn timings(&mut self) -> Result<Option<Timings>> {
        self.harvest()?;
        Ok(self.timings.pop_front())
    }
}

impl Drop for Direct3d12 {
    fn drop(&mut self) {
        let _ = self.wait_for(self.last);
        let _ = self.core.wait_for_copies(self.adopted);
    }
}

fn block(resource: ID3D12Resource, size: u64) -> Block {
    // SAFETY: Returns the address of a buffer.
    let address = unsafe { resource.GetGPUVirtualAddress() };
    Block {
        resource: Shared(resource),
        size,
        address,
    }
}

impl Direct3d12 {
    fn view(
        &self,
        slot: &Slot,
        resource: &Resource,
        to: D3D12_CPU_DESCRIPTOR_HANDLE,
    ) -> Result<()> {
        let device = &self.core.device.0;
        match (slot.binding, *resource) {
            (Binding::Constant { .. }, Resource::Constant(r)) => {
                let desc = D3D12_CONSTANT_BUFFER_VIEW_DESC {
                    BufferLocation: self.buffers.get(r.buffer)?.address + r.offset,
                    SizeInBytes: r.size.next_multiple_of(256) as u32,
                };
                // SAFETY: The descriptor belongs to a group that no list uses yet.
                unsafe { device.CreateConstantBufferView(Some(&desc), to) }
            }
            (Binding::Storage { stride }, Resource::Storage(r)) => {
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_SRV {
                            FirstElement: r.offset / stride as u64,
                            NumElements: (r.size / stride as u64) as u32,
                            StructureByteStride: stride,
                            Flags: D3D12_BUFFER_SRV_FLAG_NONE,
                        },
                    },
                    ..Default::default()
                };
                let buffer = &self.buffers.get(r.buffer)?.resource.0;
                // SAFETY: As above.
                unsafe { device.CreateShaderResourceView(buffer, Some(&desc), to) }
            }
            (Binding::StorageWrite { stride }, Resource::StorageWrite(r)) => {
                let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D12_BUFFER_UAV {
                            FirstElement: r.offset / stride as u64,
                            NumElements: (r.size / stride as u64) as u32,
                            StructureByteStride: stride,
                            ..Default::default()
                        },
                    },
                    ..Default::default()
                };
                let buffer = &self.buffers.get(r.buffer)?.resource.0;
                // SAFETY: As above.
                unsafe {
                    device.CreateUnorderedAccessView(
                        buffer,
                        None::<&ID3D12Resource>,
                        Some(&desc),
                        to,
                    )
                }
            }
            (Binding::TextureWrite { .. }, Resource::TextureWrite(v)) => {
                let t = self.textures.get(v.texture)?;
                let desc = written_view(&v, t.formats);
                // SAFETY: As above.
                unsafe {
                    device.CreateUnorderedAccessView(
                        &t.resource.0,
                        None::<&ID3D12Resource>,
                        Some(&desc),
                        to,
                    )
                }
            }
            (Binding::Sampled { .. } | Binding::PixelInput { .. }, Resource::Texture(v)) => {
                let t = self.textures.get(v.texture)?;
                let desc = texture_view(&v, t.formats);
                // SAFETY: As above.
                unsafe { device.CreateShaderResourceView(&t.resource.0, Some(&desc), to) }
            }
            _ => {
                return Err(Error::invalid(format!(
                    "{:?}{} has another kind",
                    slot.binding.class(),
                    slot.register
                )));
            }
        }
        Ok(())
    }
}

fn written_view(v: &TextureView, formats: Formats) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    use D3D12_UNORDERED_ACCESS_VIEW_DESC_0 as View;
    let (mip, (layer, layers)) = (v.mips.0, v.layers);
    let (dimension, view) = match v.dimension {
        Dimension::D3 => (
            D3D12_UAV_DIMENSION_TEXTURE3D,
            View {
                Texture3D: D3D12_TEX3D_UAV {
                    MipSlice: mip,
                    FirstWSlice: 0,
                    WSize: u32::MAX,
                },
            },
        ),
        Dimension::D2 => (
            D3D12_UAV_DIMENSION_TEXTURE2D,
            View {
                Texture2D: D3D12_TEX2D_UAV {
                    MipSlice: mip,
                    PlaneSlice: 0,
                },
            },
        ),
        _ => (
            D3D12_UAV_DIMENSION_TEXTURE2DARRAY,
            View {
                Texture2DArray: D3D12_TEX2D_ARRAY_UAV {
                    MipSlice: mip,
                    FirstArraySlice: layer,
                    ArraySize: layers,
                    PlaneSlice: 0,
                },
            },
        ),
    };
    D3D12_UNORDERED_ACCESS_VIEW_DESC {
        Format: formats.target,
        ViewDimension: dimension,
        Anonymous: view,
    }
}

fn texture_view(v: &TextureView, formats: Formats) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    use D3D12_SHADER_RESOURCE_VIEW_DESC_0 as View;
    let (first, mips) = v.mips;
    let (layer, layers) = v.layers;
    let (dimension, view) = match v.dimension {
        Dimension::D2 => (
            D3D12_SRV_DIMENSION_TEXTURE2D,
            View {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: first,
                    MipLevels: mips,
                    ..Default::default()
                },
            },
        ),
        Dimension::D2Array => (
            D3D12_SRV_DIMENSION_TEXTURE2DARRAY,
            View {
                Texture2DArray: D3D12_TEX2D_ARRAY_SRV {
                    MostDetailedMip: first,
                    MipLevels: mips,
                    FirstArraySlice: layer,
                    ArraySize: layers,
                    ..Default::default()
                },
            },
        ),
        Dimension::Cube | Dimension::CubeArray => (
            D3D12_SRV_DIMENSION_TEXTURECUBEARRAY,
            View {
                TextureCubeArray: D3D12_TEXCUBE_ARRAY_SRV {
                    MostDetailedMip: first,
                    MipLevels: mips,
                    First2DArrayFace: layer,
                    NumCubes: layers / 6,
                    ..Default::default()
                },
            },
        ),
        Dimension::D3 => (
            D3D12_SRV_DIMENSION_TEXTURE3D,
            View {
                Texture3D: D3D12_TEX3D_SRV {
                    MostDetailedMip: first,
                    MipLevels: mips,
                    ..Default::default()
                },
            },
        ),
    };
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: formats.sampled,
        ViewDimension: dimension,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: view,
    }
}
