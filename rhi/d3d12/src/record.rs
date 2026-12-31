use super::{
    Shared,
    barrier::{Batch, OldBatch, Part, born, states},
    device::{Direct3d12, PipelineEntry, Reading, TargetEntry},
    format::formats,
    marks::Passes,
    memory::{Core, Page, lock, write_rows},
    support::STREAMS,
};
use std::{
    collections::HashMap, ffi::CString, mem::ManuallyDrop, ops::Range, sync::atomic::Ordering,
};
use taktvale_gpu::*;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct3D12::*, Dxgi::Common::*},
    },
    core::Interface,
};

const PIX_EVENT_ANSI_VERSION: u32 = 1;

pub struct List {
    allocator: Shared<ID3D12CommandAllocator>,
    pub list: Shared<ID3D12GraphicsCommandList4>,
    pub modern: Option<Shared<ID3D12GraphicsCommandList7>>,
}
impl List {
    pub fn new(core: &Core) -> Result<Self> {
        core.count();
        core.count();
        Self::make(core).map_err(|e| core.fault("command list", e))
    }
    fn make(core: &Core) -> windows::core::Result<Self> {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        // SAFETY: Creates objects. The list is closed before anybody sees it.
        let (allocator, list) = unsafe {
            let device = &core.device.0;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind)?;
            let none = None::<&ID3D12PipelineState>;
            let list: ID3D12GraphicsCommandList4 =
                device.CreateCommandList(0, kind, &allocator, none)?;
            list.Close()?;
            (allocator, list)
        };
        let modern = match core.modern {
            Some(_) => Some(Shared(list.cast()?)),
            None => None,
        };
        Ok(Self {
            allocator: Shared(allocator),
            list: Shared(list),
            modern,
        })
    }
    fn open(&self, d: &Direct3d12) -> Result<()> {
        // SAFETY: The slot of this list is free, so the GPU is done with it.
        unsafe {
            let reset = self.allocator.0.Reset();
            reset
                .and_then(|()| {
                    self.list
                        .0
                        .Reset(&self.allocator.0, None::<&ID3D12PipelineState>)
                })
                .map_err(|e| d.core.fault("command list", e))?;
        }
        self.heaps(d);
        Ok(())
    }
    fn heaps(&self, d: &Direct3d12) {
        // SAFETY: The list is open, and the heap lives as long as the device.
        unsafe {
            self.list
                .0
                .SetDescriptorHeaps(&[Some(d.views.heap.0.clone())])
        }
    }
    fn close(&self, core: &Core) -> Result<()> {
        // SAFETY: The list is open and belongs to the caller.
        unsafe { self.list.0.Close() }.map_err(|e| core.fault("command list", e))
    }
}

#[derive(Default)]
struct Tracked {
    buffers: HashMap<Buffer, (D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES)>,
    textures: HashMap<(Texture, u32), D3D12_RESOURCE_STATES>,
}

pub struct Recording<'a> {
    pub(super) d: &'a mut Direct3d12,
    pub(super) slot: usize,
}

struct Lent<'r> {
    d: &'r Direct3d12,
    slot: usize,
    list: Option<List>,
}
impl Drop for Lent<'_> {
    fn drop(&mut self) {
        if let Some(l) = self.list.take() {
            let _ = l.close(&self.d.core);
            lock(&self.d.slots[self.slot].lists).push(l)
        }
    }
}

pub struct Commands<'r> {
    lent: Lent<'r>,
    page: Option<Page>,
    fault: Option<Error>,
    spans: Vec<(u16, u32, u32)>,
    passes: Passes,
    tracked: Tracked,
    surfaces: Vec<Surface>,
    reads: Vec<Readback>,
}
pub struct Finished {
    list: List,
    of: (DeviceId, u64),
    fault: Option<Error>,
    spans: Vec<(u16, u32, u32)>,
    passes: Passes,
    tracked: Tracked,
    surfaces: Vec<Surface>,
    reads: Vec<Readback>,
}

impl taktvale_gpu::Recording for Recording<'_> {
    type Commands<'r>
        = Commands<'r>
    where
        Self: 'r;
    type Finished = Finished;

    fn commands(&self) -> Result<Commands<'_>> {
        Ok(Commands {
            lent: lend(self.d, self.slot)?,
            page: None,
            fault: None,
            spans: vec![],
            passes: vec![],
            tracked: Tracked::default(),
            surfaces: vec![],
            reads: vec![],
        })
    }

    fn submit(self, finished: impl IntoIterator<Item = Finished>) -> Result<Submission> {
        let Recording { d, slot } = self;
        let mut finished: Vec<Finished> = finished.into_iter().collect();
        let of = (taktvale_gpu::Device::id(d), d.recordings);
        if finished.iter().any(|f| f.of != of) {
            return Err(Error::Stale("commands of another recording".into()));
        }
        let mut wrong = finished.iter_mut().find_map(|f| f.fault.take());
        for f in &finished {
            wrong = wrong.or(f.list.close(&d.core).err())
        }
        if let Some(wrong) = wrong {
            lock(&d.slots[slot].lists).extend(finished.into_iter().map(|f| f.list));
            return Err(wrong);
        }
        let mut seen: HashMap<Buffer, D3D12_RESOURCE_STATES> = HashMap::new();
        let mut first = vec![];
        for f in &finished {
            for (&buffer, &(from, to)) in &f.tracked.buffers {
                if seen.insert(buffer, to).is_none() && from != D3D12_RESOURCE_STATE_COMMON {
                    first.push((buffer, from))
                }
            }
        }
        let take = |d: &Direct3d12| lend(d, slot).map(|mut l| l.list.take().unwrap());
        let (head, tail) = (take(d)?, take(d)?);
        // SAFETY: Both lists are open and belong to this submission.
        unsafe {
            head.list
                .0
                .EndQuery(&d.slots[slot].stamps.0, D3D12_QUERY_TYPE_TIMESTAMP, 0)
        }
        d.prologue(&head, &first)?;
        let mut shown = Batch::default();
        let mut shown_old = OldBatch::default();
        for f in &finished {
            for &s in &f.surfaces {
                let screen = d.screens.get(s)?;
                let image = &screen.images[screen.at].0;
                shown.present(image, Access::COLOR);
                shown_old.change(image, 0, states(Access::COLOR), D3D12_RESOURCE_STATE_COMMON)
            }
        }
        match &tail.modern {
            Some(l) => shown.record(&l.0),
            None => shown_old.record(&tail.list.0),
        }
        for f in &mut finished {
            let s = &mut d.slots[slot];
            s.spans.append(&mut f.spans);
            for ((texture, index), state) in f.tracked.textures.drain() {
                if let Ok(t) = d.textures.get_mut(texture) {
                    t.last[index as usize] = state
                }
            }
        }
        let s = &d.slots[slot];
        let kind = D3D12_QUERY_TYPE_TIMESTAMP;
        let most = 512;
        let count = s.next.load(Ordering::Relaxed).min(most);
        // SAFETY: The ticks buffer has room for every query of the heap.
        unsafe {
            tail.list.0.EndQuery(&s.stamps.0, kind, 1);
            tail.list
                .0
                .ResolveQueryData(&s.stamps.0, kind, 0, count, &s.ticks.0, 0)
        }
        head.close(&d.core)?;
        tail.close(&d.core)?;
        if let Some(marks) = &d.core.marks {
            let passes = finished.iter_mut().map(|f| std::mem::take(&mut f.passes));
            marks.sent(passes.flatten().collect())
        }
        let all: Vec<&List> = [&head]
            .into_iter()
            .chain(finished.iter().map(|f| &f.list))
            .chain([&tail])
            .collect();
        let lists: Vec<Option<ID3D12CommandList>> =
            all.iter().map(|l| l.list.0.cast().ok()).collect();
        // SAFETY: Every list is closed, and what it uses lives until the fence
        // reaches this submission.
        unsafe { d.queue.0.ExecuteCommandLists(&lists) }
        let mut presented = Ok(());
        for f in &finished {
            for &s in &f.surfaces {
                let done = d.screens.get_mut(s)?.present(&d.core);
                presented = presented.and(done)
            }
        }
        d.last += 1;
        // SAFETY: The fence belongs to this device. It also covers presenting.
        unsafe { d.queue.0.Signal(&d.fence.0, d.last) }.map_err(|e| d.core.fault("submit", e))?;
        for f in &finished {
            for &r in &f.reads {
                lock(&d.readings).get_mut(r)?.submission = Some(d.last)
            }
        }
        d.forget_readings();
        let s = &mut d.slots[slot];
        s.submission = d.last;
        s.pending = true;
        lock(&s.lists).extend(finished.into_iter().map(|f| f.list).chain([head, tail]));
        presented?;
        Ok(Submission(d.last))
    }
}

fn lend(d: &Direct3d12, slot: usize) -> Result<Lent<'_>> {
    let free = lock(&d.slots[slot].lists).pop();
    let list = match free {
        Some(l) => l,
        None => List::new(&d.core)?,
    };
    list.open(d)?;
    Ok(Lent {
        d,
        slot,
        list: Some(list),
    })
}

impl<'r> Commands<'r> {
    /// Calls of Direct3D 12 between two passes. They leave the list open, outside
    /// of a render pass and without a predicate, and every resource in the access
    /// that the last barrier gave it, see `layout` and `states`.
    pub fn native(
        &mut self,
        name: &str,
        timer: Option<u16>,
        calls: impl FnOnce(&Direct3d12, &ID3D12GraphicsCommandList4) -> Result<()>,
    ) {
        if self.fault.is_some() {
            return;
        }
        let started = self.start(name, timer);
        let done = calls(self.d(), self.list());
        self.keep(done);
        self.lent.list.as_ref().unwrap().heaps(self.d());
        self.stop(started)
    }
    fn d(&self) -> &'r Direct3d12 {
        self.lent.d
    }
    fn list(&self) -> &ID3D12GraphicsCommandList4 {
        &self.lent.list.as_ref().unwrap().list.0
    }
    fn keep(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.fault.get_or_insert(e);
        }
    }
    fn stamp(&self) -> Option<u32> {
        let slot = &self.d().slots[self.lent.slot];
        let at = slot.next.fetch_add(1, Ordering::Relaxed);
        (at < 512).then(|| {
            // SAFETY: Every index is given out once per submission.
            unsafe {
                self.list()
                    .EndQuery(&slot.stamps.0, D3D12_QUERY_TYPE_TIMESTAMP, at)
            };
            at
        })
    }
    fn start(&mut self, name: &str, timer: Option<u16>) -> Option<(u16, u32)> {
        let name = CString::new(name).unwrap_or_default();
        let text = name.as_bytes_with_nul();
        let (at, size) = (text.as_ptr().cast(), text.len() as u32);
        // SAFETY: The list copies the text.
        unsafe {
            self.list()
                .BeginEvent(PIX_EVENT_ANSI_VERSION, Some(at), size)
        }
        if let Some(marks) = &self.d().core.marks {
            let pass = marks.begin(self.list());
            self.passes.push((pass, name))
        }
        timer.and_then(|t| Some((t, self.stamp()?)))
    }
    fn stop(&mut self, started: Option<(u16, u32)>) {
        if let Some((timer, from)) = started
            && let Some(to) = self.stamp()
        {
            self.spans.push((timer, from, to))
        }
        if let (Some(marks), Some(pass)) = (&self.d().core.marks, self.passes.last()) {
            marks.end(self.list(), pass.0)
        }
        // SAFETY: `start` began the event.
        unsafe { self.list().EndEvent() }
    }

    fn change(&mut self, barriers: &[Barrier]) -> Result<()> {
        let d = self.d();
        let mut batch = Batch::default();
        for b in barriers {
            match *b {
                Barrier::Buffer {
                    buffer,
                    before,
                    after,
                } => batch.buffer(&d.buffers.get(buffer)?.resource.0, before, after),
                Barrier::Texture {
                    texture,
                    mips,
                    layers,
                    before,
                    after,
                } => {
                    let t = d.textures.get(texture)?;
                    batch.texture(
                        &t.resource.0,
                        t.formats.planes,
                        Part { mips, layers },
                        before,
                        after,
                    )
                }
                Barrier::Begin {
                    texture,
                    before,
                    others,
                    after,
                } => {
                    let t = d.textures.get(texture)?;
                    let part = Part {
                        mips: (0, t.desc.mips),
                        layers: (0, t.desc.layers),
                    };
                    batch.begin(
                        &t.resource.0,
                        (t.formats.planes, t.desc.uses),
                        part,
                        (before, others),
                        after,
                    )
                }
            }
        }
        let list = self.lent.list.as_ref().unwrap().modern.as_ref().unwrap();
        batch.record(&list.0);
        Ok(())
    }
    fn change_states(&mut self, barriers: &[Barrier]) -> Result<()> {
        let d = self.d();
        let (mut batch, mut discarded) = (OldBatch::default(), vec![]);
        let (mut second, mut detours) = (OldBatch::default(), vec![]);
        for b in barriers {
            match *b {
                Barrier::Buffer {
                    buffer,
                    before,
                    after,
                } => {
                    let resource = &d.buffers.get(buffer)?.resource.0;
                    let known = self.tracked.buffers.get(&buffer).copied();
                    let from = match (known, before) {
                        (Some((_, last)), Access::NONE) => last,
                        (None, Access::NONE) => D3D12_RESOURCE_STATE_COMMON,
                        _ => states(before),
                    };
                    batch.change(resource, 0, from, states(after));
                    let first = known.map_or(from, |k| k.0);
                    self.tracked.buffers.insert(buffer, (first, states(after)));
                }
                Barrier::Texture {
                    texture,
                    mips,
                    layers,
                    before,
                    after,
                } => {
                    let part = Part { mips, layers };
                    if (before, after) == (Access::NONE, Access::RESOLVE) {
                        detours.push((texture, part, before, Access::COLOR, after));
                        continue;
                    }
                    self.old_texture(&mut batch, texture, part, before, after)?
                }
                Barrier::Begin {
                    texture,
                    before,
                    after,
                    ..
                } => {
                    let t = d.textures.get(texture)?;
                    batch.begin(&t.resource.0);
                    let part = Part {
                        mips: (0, t.desc.mips),
                        layers: (0, t.desc.layers),
                    };
                    let first = born(t.desc.uses, after);
                    if first != after {
                        detours.push((texture, part, before, first, after));
                        continue;
                    }
                    self.old_texture(&mut batch, texture, part, before, after)?;
                    let all = Access::COLOR | Access::DEPTH_WRITE | Access::STORAGE_WRITE;
                    if all.contains(after) {
                        discarded.push(t.resource.0.clone())
                    }
                }
            }
        }
        for &(texture, part, before, first, _) in &detours {
            self.old_texture(&mut batch, texture, part, before, first)?;
            discarded.push(d.textures.get(texture)?.resource.0.clone())
        }
        batch.record(self.list());
        for resource in discarded {
            // SAFETY: The resource was just brought into the state this needs.
            unsafe { self.list().DiscardResource(&resource, None) }
        }
        for (texture, part, _, first, after) in detours {
            self.old_texture(&mut second, texture, part, first, after)?
        }
        second.record(self.list());
        Ok(())
    }
    fn old_texture(
        &mut self,
        batch: &mut OldBatch,
        texture: Texture,
        part: Part,
        before: Access,
        after: Access,
    ) -> Result<()> {
        let t = self.d().textures.get(texture)?;
        let to = states(after);
        if before != Access::NONE {
            batch.texture(
                &t.resource.0,
                (&t.desc, t.formats),
                part,
                states(before),
                to,
            )
        }
        for layer in part.layers.0..part.layers.0 + part.layers.1 {
            for mip in part.mips.0..part.mips.0 + part.mips.1 {
                let index = mip + layer * t.desc.mips;
                let last = self.tracked.textures.insert((texture, index), to);
                if before == Access::NONE {
                    let from = last.unwrap_or(t.last[index as usize]);
                    let one = Part {
                        mips: (mip, 1),
                        layers: (layer, 1),
                    };
                    batch.texture(&t.resource.0, (&t.desc, t.formats), one, from, to)
                }
            }
        }
        Ok(())
    }

    pub(super) fn read_shown(
        &mut self,
        image: &ID3D12Resource,
        desc: &TextureDesc,
    ) -> Result<Readback> {
        let part = Part {
            mips: (0, 1),
            layers: (0, 1),
        };
        let common = D3D12_RESOURCE_STATE_COMMON;
        let (mut old, mut new) = (OldBatch::default(), Batch::default());
        old.change(image, 0, common, states(Access::COPY_SOURCE));
        new.common(image, 1, part, Access::COPY_SOURCE);
        let record =
            |c: &Self, old: OldBatch, new: Batch| match &c.lent.list.as_ref().unwrap().modern {
                Some(l) => new.record(&l.0),
                None => old.record(c.list()),
            };
        record(self, old, new);
        let out = self.copy_out(image, desc, (0, 0), [0, 0], desc.size)?;
        let (mut old, mut new) = (OldBatch::default(), Batch::default());
        old.change(image, 0, states(Access::COPY_SOURCE), common);
        new.present(image, Access::COPY_SOURCE);
        record(self, old, new);
        Ok(out)
    }
    fn copy_out(
        &mut self,
        image: &ID3D12Resource,
        desc: &TextureDesc,
        (index, z): (u32, u32),
        origin: [u32; 2],
        size: [u32; 2],
    ) -> Result<Readback> {
        let d = self.d();
        let row = desc.format.row_bytes(size[0]);
        let pitch = row.next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let rows = desc.format.rows(size[1]);
        let heap = D3D12_HEAP_TYPE_READBACK;
        let bytes = pitch as u64 * rows as u64;
        let buffer = d
            .core
            .buffer("readback", bytes, heap, D3D12_RESOURCE_FLAG_NONE)?;
        let to = footprint(&buffer, 0, pitch, size, desc)?;
        let from = place(image, index);
        let area = part(desc, origin, z, size);
        let area = area.as_ref().map(|a| a as *const _);
        // SAFETY: The buffer holds the whole footprint.
        unsafe { self.list().CopyTextureRegion(&to, 0, 0, 0, &from, area) }
        let reading = Reading {
            resource: Shared(buffer),
            submission: None,
            row,
            pitch,
            rows,
        };
        Ok(self.reading(reading))
    }
    fn reading(&mut self, reading: Reading) -> Readback {
        let d = self.d();
        let handle = lock(&d.readings).insert(reading);
        lock(&d.fresh).push(handle);
        self.reads.push(handle);
        handle
    }
}

impl<'r> taktvale_gpu::Commands for Commands<'r> {
    type Finished = Finished;
    type Copies = Copies<'r>;
    type Raster = Raster<'r>;
    type Compute = Compute<'r>;

    fn barriers(&mut self, barriers: &[Barrier]) {
        let done = if self.d().core.modern.is_some() {
            self.change(barriers)
        } else {
            self.change_states(barriers)
        };
        self.keep(done)
    }
    fn copies(mut self, name: &str, timer: Option<u16>) -> Copies<'r> {
        let started = self.start(name, timer);
        Copies { c: self, started }
    }
    fn raster(mut self, desc: &PassDesc) -> Raster<'r> {
        let started = self.start(desc.name, desc.timer);
        let mut r = Raster {
            c: self,
            started,
            open: false,
            streams: [None; STREAMS],
            stale: false,
            pipeline: None,
            root: None,
            area: RECT::default(),
            view: Rect::of([0; 2]),
            cut: RECT::default(),
            _resolves: Vec::with_capacity(desc.colors.len()),
            resolved: vec![],
            discarded: vec![],
        };
        let begun = r.begin(desc).map_err(|e| e.at(desc.name));
        r.c.keep(begun);
        r
    }
    fn compute(mut self, name: &str, timer: Option<u16>) -> Compute<'r> {
        let started = self.start(name, timer);
        Compute {
            c: self,
            started,
            signature: None,
        }
    }
    fn acquire(&mut self, surface: Surface) -> Result<Acquired> {
        let screen = self.d().screens.get(surface)?;
        if screen.acquired.swap(true, Ordering::Relaxed) {
            return Err(Error::invalid("a surface is acquired once per submission"));
        }
        let answer = screen.answer(&self.d().core)?;
        if answer != Acquired::Ready {
            return Ok(answer);
        }
        let image = &screen.images[screen.at].0;
        match &self.lent.list.as_ref().unwrap().modern {
            Some(l) => {
                let mut batch = Batch::default();
                batch.common(
                    image,
                    1,
                    Part {
                        mips: (0, 1),
                        layers: (0, 1),
                    },
                    Access::COLOR,
                );
                batch.record(&l.0)
            }
            None => {
                let mut batch = OldBatch::default();
                batch.change(image, 0, D3D12_RESOURCE_STATE_COMMON, states(Access::COLOR));
                batch.record(self.list())
            }
        }
        self.surfaces.push(surface);
        Ok(Acquired::Ready)
    }
    fn finish(mut self) -> Finished {
        Finished {
            list: self.lent.list.take().unwrap(),
            fault: self.fault.take(),
            spans: std::mem::take(&mut self.spans),
            passes: std::mem::take(&mut self.passes),
            tracked: std::mem::take(&mut self.tracked),
            surfaces: std::mem::take(&mut self.surfaces),
            reads: std::mem::take(&mut self.reads),
            of: (taktvale_gpu::Device::id(self.d()), self.d().recordings),
        }
    }
}

pub fn subresource(desc: &TextureDesc, mip: u32, layer: u32) -> (u32, u32) {
    match desc.shape {
        Shape::Volume { .. } => (mip, layer),
        _ => (mip + layer * desc.mips, 0),
    }
}
// Whole blocks, also where a mip ends inside of one. Depth is copied whole.
fn part(desc: &TextureDesc, [x, y]: [u32; 2], z: u32, [w, h]: [u32; 2]) -> Option<D3D12_BOX> {
    let block = desc.format.block();
    (!desc.format.is_depth()).then(|| D3D12_BOX {
        left: x,
        top: y,
        front: z,
        right: x + w.next_multiple_of(block[0]),
        bottom: y + h.next_multiple_of(block[1]),
        back: z + 1,
    })
}
pub fn place(resource: &ID3D12Resource, index: u32) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: One interface pointer that is never released through this copy.
        pResource: unsafe { std::mem::transmute_copy::<_, ManuallyDrop<_>>(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: index,
        },
    }
}
pub fn footprint(
    resource: &ID3D12Resource,
    offset: u64,
    pitch: u32,
    size: [u32; 2],
    desc: &TextureDesc,
) -> Result<D3D12_TEXTURE_COPY_LOCATION> {
    let formats =
        formats(desc.format).ok_or_else(|| Error::unsupported(format!("{:?}", desc.format)))?;
    let block = desc.format.block();
    let shape = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
        Offset: offset,
        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
            Format: formats.copied,
            Width: size[0].next_multiple_of(block[0]),
            Height: size[1].next_multiple_of(block[1]),
            Depth: 1,
            RowPitch: pitch,
        },
    };
    Ok(D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: As in `place`.
        pResource: unsafe { std::mem::transmute_copy::<_, ManuallyDrop<_>>(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: shape,
        },
    })
}

pub struct Copies<'r> {
    c: Commands<'r>,
    started: Option<(u16, u32)>,
}
impl Copies<'_> {
    fn send(
        &mut self,
        to: TexturePart,
        size: [u32; 2],
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<()> {
        let d = self.c.d();
        let t = d.textures.get(to.texture)?;
        let row = t.desc.format.row_bytes(size[0]);
        let rows = t.desc.format.rows(size[1]);
        let needed = (rows as usize - 1) * row_bytes as usize + row as usize;
        if row_bytes < row || bytes.len() < needed {
            return Err(Error::invalid("fewer bytes than texels"));
        }
        let pitch = row.next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let align = D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64;
        let arena = &mut *lock(&d.slots[self.c.lent.slot].arena);
        let (from, at) = arena.take(&d.core, pitch as u64 * rows as u64, align, |c, at| {
            write_rows(c, at, pitch, row, row_bytes, &bytes[..needed])
        })?;
        let from = footprint(&from.resource.0, at, pitch, size, &t.desc)?;
        let (index, z) = subresource(&t.desc, to.mip, to.layer);
        // SAFETY: The rows were written above.
        unsafe {
            let to_place = place(&t.resource.0, index);
            self.c
                .list()
                .CopyTextureRegion(&to_place, to.origin[0], to.origin[1], z, &from, None)
        }
        Ok(())
    }
}
impl<'r> taktvale_gpu::Copies for Copies<'r> {
    type Commands = Commands<'r>;

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, bytes: &[u8]) {
        let d = self.c.d();
        let done = d.buffers.get(buffer).and_then(|b| {
            if offset + bytes.len() as u64 > b.size {
                return Err(Error::invalid("a write past the end of a buffer"));
            }
            let arena = &mut *lock(&d.slots[self.c.lent.slot].arena);
            let (from, at) =
                arena.take(&d.core, bytes.len() as u64, 16, |c, at| c.write(at, bytes))?;
            // SAFETY: Both ranges are inside of their buffers.
            unsafe {
                self.c.list().CopyBufferRegion(
                    &b.resource.0,
                    offset,
                    &from.resource.0,
                    at,
                    bytes.len() as u64,
                )
            }
            Ok(())
        });
        self.c.keep(done)
    }
    fn write_texture(&mut self, to: TexturePart, size: [u32; 2], row_bytes: u32, bytes: &[u8]) {
        let done = self.send(to, size, row_bytes, bytes);
        self.c.keep(done)
    }
    fn copy_texture(&mut self, from: TexturePart, to: TexturePart, size: [u32; 2]) {
        let d = self.c.d();
        let copy = || {
            let (a, b) = (d.textures.get(from.texture)?, d.textures.get(to.texture)?);
            let (index, z) = subresource(&a.desc, from.mip, from.layer);
            let (index_to, z_to) = subresource(&b.desc, to.mip, to.layer);
            let area = part(&a.desc, from.origin, z, size);
            let area = area.as_ref().map(|a| a as *const _);
            let (a, b) = (place(&a.resource.0, index), place(&b.resource.0, index_to));
            // SAFETY: The runtime checks the areas against both textures.
            unsafe {
                self.c
                    .list()
                    .CopyTextureRegion(&b, to.origin[0], to.origin[1], z_to, &a, area)
            }
            Ok(())
        };
        let done = copy();
        self.c.keep(done)
    }
    fn unpack_texture(&mut self, from: BufferImage, to: TexturePart, size: [u32; 2]) {
        let d = self.c.d();
        let copy = || {
            let (b, t) = (d.buffers.get(from.buffer)?, d.textures.get(to.texture)?);
            let source = footprint(&b.resource.0, from.offset, from.row_bytes, size, &t.desc)?;
            let (index, z) = subresource(&t.desc, to.mip, to.layer);
            let target = place(&t.resource.0, index);
            // SAFETY: The runtime checks the footprint against the buffer.
            unsafe {
                self.c.list().CopyTextureRegion(
                    &target,
                    to.origin[0],
                    to.origin[1],
                    z,
                    &source,
                    None,
                )
            }
            Ok(())
        };
        let done = copy();
        self.c.keep(done)
    }
    fn read_texture(&mut self, from: TexturePart, size: [u32; 2]) -> Result<Readback> {
        let t = self.c.d().textures.get(from.texture)?;
        let place = subresource(&t.desc, from.mip, from.layer);
        self.c
            .copy_out(&t.resource.0, &t.desc, place, from.origin, size)
    }
    fn read_buffer(&mut self, from: Buffer, offset: u64, size: u64) -> Result<Readback> {
        let d = self.c.d();
        let b = d.buffers.get(from)?;
        let heap = D3D12_HEAP_TYPE_READBACK;
        let buffer = d
            .core
            .buffer("readback", size, heap, D3D12_RESOURCE_FLAG_NONE)?;
        // SAFETY: The runtime checks the range against the source.
        unsafe {
            self.c
                .list()
                .CopyBufferRegion(&buffer, 0, &b.resource.0, offset, size)
        }
        let reading = Reading {
            resource: Shared(buffer),
            submission: None,
            row: size as u32,
            pitch: size as u32,
            rows: 1,
        };
        Ok(self.c.reading(reading))
    }
    fn end(mut self) -> Commands<'r> {
        self.c.stop(self.started);
        self.c
    }
}

pub struct Raster<'r> {
    c: Commands<'r>,
    started: Option<(u16, u32)>,
    open: bool,
    streams: [Option<(Buffer, u64)>; STREAMS],
    stale: bool,
    pipeline: Option<&'r PipelineEntry>,
    root: Option<&'r super::pipeline::Root>,
    area: RECT,
    view: Rect,
    cut: RECT,
    // The runtime reads them again when the pass ends, so they never move.
    _resolves: Vec<D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_SUBRESOURCE_PARAMETERS>,
    resolved: Vec<(Image<'r>, Image<'r>)>,
    discarded: Vec<(&'r Shared<ID3D12Resource>, u32)>,
}

struct Image<'r> {
    resource: &'r Shared<ID3D12Resource>,
    format: DXGI_FORMAT,
    place: Option<u32>,
    part: Part,
    index: u32,
}
fn image(d: &Direct3d12, view: ColorView) -> Result<Image<'_>> {
    Ok(match view {
        ColorView::Surface(s) => {
            let s = d.screens.get(s)?;
            Image {
                resource: &s.images[s.at],
                format: formats(s.info.format).unwrap().target,
                place: Some(s.places[s.at]),
                part: Part {
                    mips: (0, 1),
                    layers: (0, 1),
                },
                index: 0,
            }
        }
        ColorView::Texture {
            texture,
            mip,
            layer,
        } => {
            let t = d.textures.get(texture)?;
            Image {
                resource: &t.resource,
                format: t.formats.target,
                place: None,
                part: Part {
                    mips: (mip, 1),
                    layers: (layer, 1),
                },
                index: mip + layer * t.desc.mips,
            }
        }
    })
}
fn discard(list: &ID3D12GraphicsCommandList4, resource: &ID3D12Resource, index: u32) {
    let region = D3D12_DISCARD_REGION {
        FirstSubresource: index,
        NumSubresources: 1,
        ..Default::default()
    };
    // SAFETY: The resource is an attachment that the pass may write, so it is in
    // the state that this needs.
    unsafe { list.DiscardResource(resource, Some(&region)) }
}

fn rect(r: Rect) -> RECT {
    RECT {
        left: r.x as i32,
        top: r.y as i32,
        right: (r.x + r.w) as i32,
        bottom: (r.y + r.h) as i32,
    }
}
fn access(
    kind: D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE,
    clear: D3D12_CLEAR_VALUE,
) -> D3D12_RENDER_PASS_BEGINNING_ACCESS {
    D3D12_RENDER_PASS_BEGINNING_ACCESS {
        Type: kind,
        Anonymous: D3D12_RENDER_PASS_BEGINNING_ACCESS_0 {
            Clear: D3D12_RENDER_PASS_BEGINNING_ACCESS_CLEAR_PARAMETERS { ClearValue: clear },
        },
    }
}
fn ending(store: Store) -> D3D12_RENDER_PASS_ENDING_ACCESS {
    D3D12_RENDER_PASS_ENDING_ACCESS {
        Type: match store {
            Store::Keep => D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_PRESERVE,
            Store::Discard => D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_DISCARD,
        },
        ..Default::default()
    }
}

impl Raster<'_> {
    /// Draws of Direct3D 12 inside of the pass, with its attachments and what
    /// else the calls bind. They leave the pass open and the attachments as they
    /// are. Afterwards the next draw needs a pipeline, groups, data and streams.
    pub fn native(
        &mut self,
        calls: impl FnOnce(&Direct3d12, &ID3D12GraphicsCommandList4) -> Result<()>,
    ) {
        if !self.open || self.c.fault.is_some() {
            return;
        }
        let done = calls(self.c.d(), self.c.list());
        self.c.keep(done);
        self.c.lent.list.as_ref().unwrap().heaps(self.c.d());
        // SAFETY: Nothing is bound in place of the index buffer.
        unsafe { self.c.list().IASetIndexBuffer(None) }
        (self.pipeline, self.root) = (None, None);
        self.streams = [None; STREAMS];
        self.viewport_of(self.view);
        self.cut(self.cut)
    }
    fn begin(&mut self, desc: &PassDesc) -> Result<()> {
        let d = self.c.d();
        let target = d.targets.get(desc.target)?;
        if let Some((surface, chain)) = target.surface
            && d.screens.get(surface)?.info.chain != chain
        {
            return Err(Error::invalid(
                "the surface has newer images than its target",
            ));
        }
        if d.tiers.render_passes {
            self.begin_pass(target, desc)?
        } else {
            self.bind(target, desc)?
        }
        self.open = true;
        let whole = Rect::of(target.size);
        self.area = rect(desc.area.unwrap_or(whole));
        (self.view, self.cut) = (whole, self.area);
        self.viewport_of(whole);
        self.cut(self.area);
        Ok(())
    }
    fn begin_pass(&mut self, target: &TargetEntry, desc: &PassDesc) -> Result<()> {
        let d = self.c.d();
        let mut colors = vec![];
        for (entry, ops) in target.colors.iter().zip(desc.colors) {
            let source = image(d, entry.view)?;
            let format = source.format;
            let clear = |c| D3D12_CLEAR_VALUE {
                Format: format,
                Anonymous: D3D12_CLEAR_VALUE_0 { Color: c },
            };
            let begin = match ops.load {
                Load::Keep => access(
                    D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_PRESERVE,
                    clear([0.; 4]),
                ),
                Load::Clear(c) => access(D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR, clear(c)),
                Load::Undefined => access(
                    D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_DISCARD,
                    clear([0.; 4]),
                ),
            };
            let mut end = ending(ops.store);
            if let Some(resolve) = entry.resolve {
                let to = image(d, resolve)?;
                let part = D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_SUBRESOURCE_PARAMETERS {
                    SrcSubresource: source.index,
                    DstSubresource: to.index,
                    SrcRect: rect(Rect::of(target.size)),
                    ..Default::default()
                };
                end.Type = D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_RESOLVE;
                let resolve = D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_PARAMETERS {
                    // SAFETY: Borrowed pointers. Both textures outlive the submission.
                    pSrcResource: unsafe {
                        std::mem::transmute_copy::<_, ManuallyDrop<_>>(&source.resource.0)
                    },
                    // SAFETY: As above.
                    pDstResource: unsafe {
                        std::mem::transmute_copy::<_, ManuallyDrop<_>>(&to.resource.0)
                    },
                    SubresourceCount: 1,
                    pSubresourceParameters: self
                        ._resolves
                        .as_ptr()
                        .wrapping_add(self._resolves.len()),
                    Format: format,
                    ResolveMode: D3D12_RESOLVE_MODE_AVERAGE,
                    PreserveResolveSource: (ops.store == Store::Keep).into(),
                };
                end.Anonymous.Resolve = ManuallyDrop::new(resolve);
                self._resolves.push(part)
            }
            colors.push(D3D12_RENDER_PASS_RENDER_TARGET_DESC {
                cpuDescriptor: d.colors.cpu(source.place.unwrap_or(entry.place)),
                BeginningAccess: begin,
                EndingAccess: end,
            })
        }
        let (mut depth, mut flags) = (None, D3D12_RENDER_PASS_FLAG_NONE);
        if let (Some((view, at)), Some(ops)) = (&target.depth, desc.depth) {
            let t = d.textures.get(view.texture)?;
            let clear = |depth| D3D12_CLEAR_VALUE {
                Format: t.formats.target,
                Anonymous: D3D12_CLEAR_VALUE_0 {
                    DepthStencil: D3D12_DEPTH_STENCIL_VALUE {
                        Depth: depth,
                        Stencil: 0,
                    },
                },
            };
            let begin = match ops.load {
                Load::Keep => access(D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_PRESERVE, clear(0.)),
                Load::Clear(v) => access(D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR, clear(v)),
                Load::Undefined => {
                    access(D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_DISCARD, clear(0.))
                }
            };
            let nothing = D3D12_RENDER_PASS_ENDING_ACCESS {
                Type: D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_NO_ACCESS,
                ..Default::default()
            };
            let (stencil, stencil_end) = if t.formats.planes > 1 {
                (begin, ending(ops.store))
            } else {
                (
                    access(D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_NO_ACCESS, clear(0.)),
                    nothing,
                )
            };
            if ops.read_only {
                flags |= D3D12_RENDER_PASS_FLAG_BIND_READ_ONLY_DEPTH;
                if t.formats.planes > 1 {
                    flags |= D3D12_RENDER_PASS_FLAG_BIND_READ_ONLY_STENCIL
                }
            }
            depth = Some(D3D12_RENDER_PASS_DEPTH_STENCIL_DESC {
                cpuDescriptor: d.depths.cpu(at + u32::from(ops.read_only)),
                DepthBeginningAccess: begin,
                StencilBeginningAccess: stencil,
                DepthEndingAccess: ending(ops.store),
                StencilEndingAccess: stencil_end,
            })
        }
        let list = self.c.list();
        // SAFETY: The descriptions outlive the call. What the runtime reads at
        // the end of the pass is kept in `_resolves`.
        unsafe {
            let depth = depth.as_ref().map(|d| d as *const _);
            let colors = (!colors.is_empty()).then_some(&colors[..]);
            list.BeginRenderPass(colors, depth, flags)
        }
        Ok(())
    }
    fn bind(&mut self, target: &TargetEntry, desc: &PassDesc) -> Result<()> {
        let (d, list) = (self.c.d(), self.c.list());
        let (mut colors, mut depth) = (vec![], None);
        for (entry, ops) in target.colors.iter().zip(desc.colors) {
            let from = image(d, entry.view)?;
            let at = d.colors.cpu(from.place.unwrap_or(entry.place));
            match ops.load {
                Load::Keep => {}
                // SAFETY: The barrier before the pass made it a render target.
                Load::Clear(c) => unsafe { list.ClearRenderTargetView(at, &c, None) },
                Load::Undefined => discard(list, &from.resource.0, from.index),
            }
            if ops.store == Store::Discard {
                self.discarded.push((from.resource, from.index))
            }
            if let Some(to) = entry.resolve {
                self.resolved.push((from, image(d, to)?))
            }
            colors.push(at)
        }
        if let (Some((view, at)), Some(ops)) = (&target.depth, desc.depth) {
            let t = d.textures.get(view.texture)?;
            let at = d.depths.cpu(at + u32::from(ops.read_only));
            let layers = (0..t.formats.planes).map(|plane| view.layer + plane * t.desc.layers);
            let planes = layers.map(|layer| (&t.resource, layer * t.desc.mips));
            match ops.load {
                Load::Keep => {}
                Load::Clear(value) => {
                    let mut flags = D3D12_CLEAR_FLAG_DEPTH;
                    if t.formats.planes > 1 {
                        flags |= D3D12_CLEAR_FLAG_STENCIL
                    }
                    let list: &ID3D12GraphicsCommandList = list;
                    // SAFETY: As above. `windows` never passes a null pointer here, and the
                    // debug layer takes any other for a clear of a part.
                    unsafe {
                        let clear = Interface::vtable(list).ClearDepthStencilView;
                        clear(list.as_raw(), at, flags, value, 0, 0, std::ptr::null())
                    }
                }
                Load::Undefined => {
                    for (resource, index) in planes.clone() {
                        discard(list, &resource.0, index)
                    }
                }
            }
            if ops.store == Store::Discard && !ops.read_only {
                self.discarded.extend(planes)
            }
            depth = Some(at)
        }
        let first = (!colors.is_empty()).then_some(colors.as_ptr());
        let depth = depth.as_ref().map(|d| d as *const _);
        // SAFETY: The list copies the descriptors.
        unsafe { list.OMSetRenderTargets(colors.len() as u32, first, false, depth) }
        Ok(())
    }
    fn unbind(&self) {
        let list = self.c.list();
        self.samples(false);
        for (from, to) in &self.resolved {
            let (a, b) = (&from.resource.0, &to.resource.0);
            // SAFETY: `samples` brought the source into its state, a barrier
            // before the pass the target. Both outlive the submission.
            unsafe { list.ResolveSubresource(b, to.index, a, from.index, from.format) }
        }
        self.samples(true);
        for (resource, index) in &self.discarded {
            discard(list, &resource.0, *index)
        }
    }
    fn samples(&self, resolved: bool) {
        let (mut old, mut new) = (OldBatch::default(), Batch::default());
        let drawn = states(Access::COLOR);
        let read = D3D12_RESOURCE_STATE_RESOLVE_SOURCE;
        let (before, after) = if resolved {
            (read, drawn)
        } else {
            (drawn, read)
        };
        for (from, _) in &self.resolved {
            old.change(&from.resource.0, from.index, before, after);
            new.samples(&from.resource.0, from.part, resolved)
        }
        match &self.c.lent.list.as_ref().unwrap().modern {
            Some(l) => new.record(&l.0),
            None => old.record(self.c.list()),
        }
    }
    fn viewport_of(&self, r: Rect) {
        let v = D3D12_VIEWPORT {
            TopLeftX: r.x as f32,
            TopLeftY: r.y as f32,
            Width: r.w as f32,
            Height: r.h as f32,
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        // SAFETY: The list copies the structure.
        unsafe { self.c.list().RSSetViewports(&[v]) }
    }
    fn cut(&self, r: RECT) {
        // SAFETY: The list copies the structure.
        unsafe { self.c.list().RSSetScissorRects(&[r]) }
    }
    fn streams(&mut self) -> bool {
        let d = self.c.d();
        if !self.open || self.c.fault.is_some() {
            return false;
        }
        let Some(pipeline) = self.pipeline else {
            self.c.keep(Err(Error::invalid("no pipeline is set")));
            return false;
        };
        if !self.stale {
            return true;
        }
        self.stale = false;
        let bind = || {
            for (i, stride) in pipeline.strides.iter().enumerate() {
                let (buffer, offset) =
                    self.streams[i].ok_or_else(|| Error::invalid("a stream without a buffer"))?;
                let b = d.buffers.get(buffer)?;
                let view = D3D12_VERTEX_BUFFER_VIEW {
                    BufferLocation: b.address + offset,
                    SizeInBytes: (b.size - offset) as u32,
                    StrideInBytes: *stride,
                };
                // SAFETY: The list copies the view. The buffer outlives the
                // submission.
                unsafe { self.c.list().IASetVertexBuffers(i as u32, Some(&[view])) }
            }
            Ok(())
        };
        let done = bind();
        let ok = done.is_ok();
        self.c.keep(done);
        ok
    }
    fn indirect(&mut self, kind: usize, args: Buffer, offset: u64, count: u32) {
        if self.streams() {
            let done = indirect(&self.c, kind, args, offset, count);
            self.c.keep(done)
        }
    }
}
fn indirect(c: &Commands, kind: usize, args: Buffer, offset: u64, count: u32) -> Result<()> {
    let d = c.d();
    let b = d.buffers.get(args)?;
    // SAFETY: The buffer holds `count` commands, or the runtime skips the rest.
    unsafe {
        let none = None::<&ID3D12Resource>;
        c.list()
            .ExecuteIndirect(&d.indirect[kind].0, count, &b.resource.0, offset, none, 0)
    }
    Ok(())
}

impl<'r> taktvale_gpu::Raster for Raster<'r> {
    type Commands = Commands<'r>;

    fn pipeline(&mut self, pipeline: Pipeline) {
        let d = self.c.d();
        let found = d
            .pipelines
            .get(pipeline)
            .and_then(|p| Ok((p, d.signatures.get(p.signature)?)));
        match found {
            Ok((p, root)) => {
                let list = self.c.list();
                // SAFETY: Pipelines and signatures live as long as the device.
                unsafe {
                    if !self.root.is_some_and(|r| std::ptr::eq(r, root)) {
                        list.SetGraphicsRootSignature(&root.signature.0)
                    }
                    list.SetPipelineState(&p.state.0);
                    if self.pipeline.map(|p| p.topology) != Some(p.topology) {
                        list.IASetPrimitiveTopology(p.topology)
                    }
                }
                (self.pipeline, self.root) = (Some(p), Some(root))
            }
            Err(e) => self.c.keep(Err(e)),
        }
        self.stale = true
    }
    fn group(&mut self, index: usize, group: Group) {
        let g = match self.c.d().groups.get(group) {
            Ok(g) => g,
            Err(e) => return self.c.keep(Err(e)),
        };
        match self.root {
            // SAFETY: The table stays valid until the group is collected.
            Some(root) => unsafe {
                if let Some(at) = root.groups[index] {
                    self.c.list().SetGraphicsRootDescriptorTable(at, g.table)
                }
            },
            None => self.c.keep(Err(Error::invalid("no pipeline is set"))),
        }
    }
    fn data(&mut self, bytes: &[u8]) {
        let done = match self.root {
            Some(root) => data(&mut self.c, root, bytes, false),
            None => Err(Error::invalid("no pipeline is set")),
        };
        self.c.keep(done)
    }
    fn vertices(&mut self, stream: usize, buffer: Buffer, offset: u64) {
        match self.streams.get_mut(stream) {
            Some(s) => *s = Some((buffer, offset)),
            None => self.c.keep(Err(Error::invalid("a stream past the limit"))),
        }
        self.stale = true
    }
    fn indices(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        let done = self.c.d().buffers.get(buffer).map(|b| {
            let view = D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: b.address + offset,
                SizeInBytes: (b.size - offset) as u32,
                Format: match format {
                    IndexFormat::U16 => DXGI_FORMAT_R16_UINT,
                    IndexFormat::U32 => DXGI_FORMAT_R32_UINT,
                },
            };
            // SAFETY: The list copies the view.
            unsafe { self.c.list().IASetIndexBuffer(Some(&view)) }
        });
        self.c.keep(done)
    }
    fn viewport(&mut self, area: Rect) {
        self.view = area;
        self.viewport_of(area)
    }
    fn scissor(&mut self, area: Rect) {
        let r = rect(area);
        self.cut = RECT {
            left: r.left.max(self.area.left),
            top: r.top.max(self.area.top),
            right: r.right.min(self.area.right),
            bottom: r.bottom.min(self.area.bottom),
        };
        self.cut(self.cut)
    }
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        if self.streams() {
            let (v, i) = (
                vertices.end - vertices.start,
                instances.end - instances.start,
            );
            // SAFETY: Reads past a stream return zero.
            unsafe {
                self.c
                    .list()
                    .DrawInstanced(v, i, vertices.start, instances.start)
            }
        }
    }
    fn draw_indexed(&mut self, indices: Range<u32>, base: i32, instances: Range<u32>) {
        if self.streams() {
            let (n, i) = (indices.end - indices.start, instances.end - instances.start);
            // SAFETY: As above.
            unsafe {
                self.c
                    .list()
                    .DrawIndexedInstanced(n, i, indices.start, base, instances.start)
            }
        }
    }
    fn draw_indirect(&mut self, args: Buffer, offset: u64, count: u32) {
        self.indirect(0, args, offset, count)
    }
    fn draw_indexed_indirect(&mut self, args: Buffer, offset: u64, count: u32) {
        self.indirect(1, args, offset, count)
    }
    fn end(mut self) -> Commands<'r> {
        if self.open && self.c.d().tiers.render_passes {
            // SAFETY: The pass was begun on this list.
            unsafe { self.c.list().EndRenderPass() }
        } else if self.open {
            self.unbind()
        }
        self.c.stop(self.started);
        self.c
    }
}

fn data(c: &mut Commands, root: &super::pipeline::Root, bytes: &[u8], compute: bool) -> Result<()> {
    let at = root
        .data
        .ok_or_else(|| Error::invalid("the signature has no per-draw data"))?;
    if bytes.len() != root.kind.bytes() as usize {
        return Err(Error::invalid("per-draw data of another size"));
    }
    if let DrawData::Range { .. } = root.kind {
        let known = c
            .page
            .as_mut()
            .and_then(|p| Some((p.address, p.put(bytes, 256)?)));
        let (base, offset) = match known {
            Some(place) => place,
            None => {
                let d = c.d();
                let arena = &mut *lock(&d.slots[c.lent.slot].arena);
                let (chunk, from) = arena.take(&d.core, Page::SIZE, 256, |_, _| {})?;
                let page = c.page.insert(Page::of(chunk, from));
                (page.address, page.put(bytes, 256).unwrap())
            }
        };
        let list = c.list();
        // SAFETY: The range stays untouched until the submission is done.
        unsafe {
            if compute {
                list.SetComputeRootConstantBufferView(at, base + offset)
            } else {
                list.SetGraphicsRootConstantBufferView(at, base + offset)
            }
        }
        return Ok(());
    }
    let list = c.list();
    let (count, from) = (bytes.len() as u32 / 4, bytes.as_ptr().cast());
    // SAFETY: The list copies the words, whose number the signature knows.
    unsafe {
        if compute {
            list.SetComputeRoot32BitConstants(at, count, from, 0)
        } else {
            list.SetGraphicsRoot32BitConstants(at, count, from, 0)
        }
    }
    Ok(())
}

pub struct Compute<'r> {
    c: Commands<'r>,
    started: Option<(u16, u32)>,
    signature: Option<Signature>,
}
impl<'r> taktvale_gpu::Compute for Compute<'r> {
    type Commands = Commands<'r>;

    fn pipeline(&mut self, pipeline: ComputePipeline) {
        let d = self.c.d();
        let done = d.computes.get(pipeline).and_then(|p| {
            let root = d.signatures.get(p.signature)?;
            // SAFETY: Pipelines and signatures live as long as the device.
            unsafe {
                if self.signature != Some(p.signature) {
                    self.c.list().SetComputeRootSignature(&root.signature.0)
                }
                self.c.list().SetPipelineState(&p.state.0)
            }
            self.signature = Some(p.signature);
            Ok(())
        });
        self.c.keep(done)
    }
    fn group(&mut self, index: usize, group: Group) {
        let d = self.c.d();
        let signature = self
            .signature
            .ok_or_else(|| Error::invalid("no pipeline is set"));
        let done = signature.and_then(|s| {
            let (root, g) = (d.signatures.get(s)?, d.groups.get(group)?);
            if let Some(at) = root.groups[index] {
                // SAFETY: The table stays valid until the group is collected.
                unsafe { self.c.list().SetComputeRootDescriptorTable(at, g.table) }
            }
            Ok(())
        });
        self.c.keep(done)
    }
    fn data(&mut self, bytes: &[u8]) {
        let d = self.c.d();
        let signature = self
            .signature
            .ok_or_else(|| Error::invalid("no pipeline is set"));
        let done = signature.and_then(|s| data(&mut self.c, d.signatures.get(s)?, bytes, true));
        self.c.keep(done)
    }
    fn dispatch(&mut self, [x, y, z]: [u32; 3]) {
        if self.c.fault.is_none() {
            // SAFETY: The groups bind everything the shader reaches.
            unsafe { self.c.list().Dispatch(x, y, z) }
        }
    }
    fn dispatch_indirect(&mut self, args: Buffer, offset: u64) {
        if self.c.fault.is_none() {
            let done = indirect(&self.c, 2, args, offset, 1);
            self.c.keep(done)
        }
    }
    fn end(mut self) -> Commands<'r> {
        self.c.stop(self.started);
        self.c
    }
}
