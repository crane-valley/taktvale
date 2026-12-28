use crate::{
    barrier::{Batch, Part, range},
    device::{Picture, Reading, STAMPS, Vulkan},
    format::clear_value,
    gpu::{CommandPool, Gpu, lock},
    loader::{at, begin, commands, extent, image_copy, slice},
    memory::{Page, Room},
    pass::Ops,
    pipeline::{Root, inline_stages},
    support::STREAMS,
};
use ash::vk;
use std::{ops::Range, sync::Arc, sync::atomic::Ordering};
use taktvale_gpu::*;

pub struct Track {
    pool: CommandPool,
    list: vk::CommandBuffer,
}
impl Track {
    pub fn new(gpu: &Arc<Gpu>) -> Result<Self> {
        let (pool, list) = commands(gpu, gpu.draws.family, "commands")?;
        Ok(Self { pool, list })
    }
}

pub struct Recording<'a> {
    d: &'a mut Vulkan,
    turn: usize,
}
impl<'a> Recording<'a> {
    pub(crate) fn new(d: &'a mut Vulkan, turn: usize) -> Self {
        Self { d, turn }
    }
}

struct Lent<'r> {
    d: &'r Vulkan,
    turn: usize,
    track: Option<Track>,
}
impl Drop for Lent<'_> {
    fn drop(&mut self) {
        if let Some(t) = self.track.take() {
            lock(&self.d.turns[self.turn].tracks).push(t)
        }
    }
}

#[derive(Default)]
struct Notes {
    fault: Option<Error>,
    spans: Vec<(u16, u32, u32)>,
    surfaces: Vec<Surface>,
    reads: Vec<Readback>,
}

pub struct Commands<'r> {
    lent: Lent<'r>,
    page: Option<Page>,
    notes: Notes,
}
pub struct Finished {
    track: Track,
    of: (DeviceId, u64),
    notes: Notes,
}

fn lend(d: &Vulkan, turn: usize) -> Result<Lent<'_>> {
    let free = lock(&d.turns[turn].tracks).pop();
    let track = match free {
        Some(t) => t,
        None => Track::new(&d.gpu)?,
    };
    begin(&d.gpu, &track.pool, track.list)?;
    let track = Some(track);
    Ok(Lent { d, turn, track })
}

impl taktvale_gpu::Recording for Recording<'_> {
    type Commands<'r>
        = Commands<'r>
    where
        Self: 'r;
    type Finished = Finished;

    fn commands(&self) -> Result<Commands<'_>> {
        Ok(Commands {
            lent: lend(self.d, self.turn)?,
            page: None,
            notes: Notes::default(),
        })
    }

    fn submit(self, finished: impl IntoIterator<Item = Finished>) -> Result<Submission> {
        let Recording { d, turn } = self;
        let mut finished: Vec<Finished> = finished.into_iter().collect();
        let of = (taktvale_gpu::Device::id(d), d.recordings);
        if finished.iter().any(|f| f.of != of) {
            return Err(Error::Stale("commands of another recording".into()));
        }
        let end = |list| {
            // SAFETY: The list is open, and nobody records into it any more.
            unsafe { d.gpu.device.end_command_buffer(list) }
                .map_err(|e| crate::gpu::fault("command list", e))
        };
        let mut wrong = finished.iter_mut().find_map(|f| f.notes.fault.take());
        for f in &finished {
            wrong = wrong.or(end(f.track.list).err())
        }
        if let Some(wrong) = wrong {
            lock(&d.turns[turn].tracks).extend(finished.into_iter().map(|f| f.track));
            return Err(wrong);
        }
        let take = |d: &Vulkan| lend(d, turn).map(|mut l| l.track.take().unwrap());
        let (head, tail) = (take(d)?, take(d)?);
        let gpu = d.gpu.clone();
        let stamps = d.turns[turn].stamps.as_ref().map(|s| s.raw);
        let used = d.turns[turn].next.load(Ordering::Relaxed).min(STAMPS);
        let stamp = |list, at| {
            if let Some(stamps) = stamps {
                let stage = vk::PipelineStageFlags::BOTTOM_OF_PIPE;
                // SAFETY: The list is open. The first list resets every query.
                unsafe { gpu.device.cmd_write_timestamp(list, stage, stamps, at) }
            }
        };
        if let Some(stamps) = stamps {
            // SAFETY: As above, and the last results were read.
            unsafe { gpu.device.cmd_reset_query_pool(head.list, stamps, 0, used) }
        }
        stamp(head.list, 0);
        let waits = d.prologue(head.list);

        let mut last = Batch::default();
        let surfaces: Vec<Surface> = finished
            .iter()
            .flat_map(|f| f.notes.surfaces.iter().copied())
            .collect();
        let (mut taken, mut drawn) = (vec![], vec![]);
        for &surface in &surfaces {
            let screen = d.screens.get(surface)?;
            let (image, format) = (screen.images[screen.at()?], screen.info.format);
            match screen.signals()? {
                Some((free, done)) => {
                    taken.push(free);
                    drawn.push(done);
                    last.shown(image, range(format, FLAT))
                }
                None => last.texture(image, format, FLAT, Access::COLOR, Access::COPY_SOURCE),
            }
        }
        if finished.iter().any(|f| !f.notes.reads.is_empty()) {
            last.host()
        }
        last.record(&gpu, tail.list);
        stamp(tail.list, 1);
        for t in [&head, &tail] {
            // SAFETY: The list is open, and nobody records into it any more.
            unsafe { gpu.device.end_command_buffer(t.list) }
                .map_err(|e| crate::gpu::fault("command list", e))?
        }

        let mut lists = vec![head.list];
        lists.extend(finished.iter().map(|f| f.track.list));
        lists.push(tail.list);
        let mut stages = vec![vk::PipelineStageFlags::TRANSFER; waits.len()];
        stages.resize(
            waits.len() + taken.len(),
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
        );
        let waits = [waits, taken].concat();
        let info = vk::SubmitInfo::default()
            .command_buffers(&lists)
            .wait_semaphores(&waits)
            .wait_dst_stage_mask(&stages)
            .signal_semaphores(&drawn);
        let ticket = gpu.submit(&gpu.draws, info)?;
        let mut presented = Ok(());
        for surface in surfaces {
            let done = d.screens.get_mut(surface)?.present();
            presented = presented.and(done)
        }
        d.last += 1;
        let submission = d.last;
        for f in &finished {
            for &r in &f.notes.reads {
                lock(&d.readings).get_mut(r)?.submission = Some(submission)
            }
        }
        d.forget_readings();
        let t = &mut d.turns[turn];
        (t.submission, t.ticket, t.pending) = (submission, Some(ticket), true);
        t.semaphores.extend(waits);
        for f in &mut finished {
            t.spans.append(&mut f.notes.spans)
        }
        let tracks = finished.into_iter().map(|f| f.track);
        lock(&t.tracks).extend(tracks.chain([head, tail]));
        presented?;
        Ok(Submission(submission))
    }
}

const FLAT: Part = Part {
    mips: (0, 1),
    layers: (0, 1),
};

impl<'r> Commands<'r> {
    /// Calls of Vulkan between two passes. They leave the command buffer open and
    /// outside of a render pass, and every resource in the access that the last
    /// barrier gave it, see `layout`.
    pub fn native(
        &mut self,
        _: &str,
        timer: Option<u16>,
        calls: impl FnOnce(&Vulkan, vk::CommandBuffer) -> Result<()>,
    ) {
        if self.notes.fault.is_some() {
            return;
        }
        let started = self.start(timer);
        let done = calls(self.d(), self.list());
        self.keep(done);
        self.stop(started)
    }
    fn d(&self) -> &'r Vulkan {
        self.lent.d
    }
    fn calls(&self) -> &'r ash::Device {
        &self.lent.d.gpu.device
    }
    fn list(&self) -> vk::CommandBuffer {
        self.lent.track.as_ref().unwrap().list
    }
    fn keep(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.notes.fault.get_or_insert(e);
        }
    }
    fn stamp(&self) -> Option<u32> {
        let turn = &self.d().turns[self.lent.turn];
        let stamps = turn.stamps.as_ref()?.raw;
        let at = turn.next.fetch_add(1, Ordering::Relaxed);
        (at < STAMPS).then(|| {
            let stage = vk::PipelineStageFlags::BOTTOM_OF_PIPE;
            // SAFETY: Every index is given out once per submission, whose first
            // list resets it.
            unsafe {
                self.calls()
                    .cmd_write_timestamp(self.list(), stage, stamps, at)
            };
            at
        })
    }
    fn start(&self, timer: Option<u16>) -> Option<(u16, u32)> {
        timer.and_then(|t| Some((t, self.stamp()?)))
    }
    fn stop(&mut self, started: Option<(u16, u32)>) {
        if let Some((timer, from)) = started
            && let Some(to) = self.stamp()
        {
            self.notes.spans.push((timer, from, to))
        }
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
                } => {
                    d.buffers.get(buffer)?;
                    batch.buffer(before, after)
                }
                Barrier::Texture {
                    texture,
                    mips,
                    layers,
                    before,
                    after,
                } => {
                    let t = d.textures.get(texture)?;
                    let part = Part { mips, layers };
                    batch.texture(t.image.raw, t.desc.format, part, before, after)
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
                    batch.begin(t.image.raw, t.desc.format, part, before | others, after)
                }
            }
        }
        batch.record(&d.gpu, self.list());
        Ok(())
    }
    fn reading(&mut self, room: Room, size: u64) -> Readback {
        let d = self.d();
        let reading = Reading {
            room,
            submission: None,
            size,
        };
        let handle = lock(&d.readings).insert(reading);
        lock(&d.fresh).push(handle);
        self.notes.reads.push(handle);
        handle
    }
    pub(crate) fn copy_out(
        &mut self,
        image: vk::Image,
        desc: &TextureDesc,
        part: (u32, u32),
        origin: [u32; 2],
        size: [u32; 2],
    ) -> Result<Readback> {
        let bytes = desc.format.bytes(size);
        let room = self.d().reading(bytes)?;
        let copy = [image_copy(desc, part, origin, size, (0, 0))];
        let layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        // SAFETY: The buffer holds every row.
        unsafe {
            self.calls()
                .cmd_copy_image_to_buffer(self.list(), image, layout, room.raw, &copy)
        }
        Ok(self.reading(room, bytes))
    }
}

impl<'r> taktvale_gpu::Commands for Commands<'r> {
    type Finished = Finished;
    type Copies = Copies<'r>;
    type Raster = Raster<'r>;
    type Compute = Compute<'r>;

    fn barriers(&mut self, barriers: &[Barrier]) {
        let done = self.change(barriers);
        self.keep(done)
    }
    fn copies(self, _: &str, timer: Option<u16>) -> Copies<'r> {
        let started = self.start(timer);
        Copies { c: self, started }
    }
    fn raster(self, desc: &PassDesc) -> Raster<'r> {
        let started = self.start(desc.timer);
        let mut r = Raster {
            c: self,
            started,
            open: false,
            streams: 0,
            needs: 0,
            root: None,
            area: Rect::of([0; 2]),
            view: Rect::of([0; 2]),
            cut: Rect::of([0; 2]),
        };
        let begun = r.begin(desc).map_err(|e| e.at(desc.name));
        r.c.keep(begun);
        r
    }
    fn compute(self, _: &str, timer: Option<u16>) -> Compute<'r> {
        let started = self.start(timer);
        Compute {
            c: self,
            started,
            root: None,
        }
    }
    fn acquire(&mut self, surface: Surface) -> Result<Acquired> {
        let screen = self.d().screens.get(surface)?;
        if screen.acquired.swap(true, Ordering::Relaxed) {
            return Err(Error::invalid("a surface is acquired once per submission"));
        }
        let answer = screen.answer()?;
        if answer != Acquired::Ready {
            return Ok(answer);
        }
        let mut batch = Batch::default();
        let image = screen.images[screen.at()?];
        batch.acquired(image, range(screen.info.format, FLAT));
        batch.record(&self.d().gpu, self.list());
        self.notes.surfaces.push(surface);
        Ok(Acquired::Ready)
    }
    fn finish(mut self) -> Finished {
        Finished {
            track: self.lent.track.take().unwrap(),
            of: (taktvale_gpu::Device::id(self.d()), self.d().recordings),
            notes: std::mem::take(&mut self.notes),
        }
    }
}

pub struct Copies<'r> {
    c: Commands<'r>,
    started: Option<(u16, u32)>,
}
impl Copies<'_> {
    fn picture(&self, part: TexturePart) -> Result<&Picture> {
        self.c.d().textures.get(part.texture)
    }
    fn fill(
        &self,
        buffer: vk::Buffer,
        to: TexturePart,
        size: [u32; 2],
        at: (u64, u32),
    ) -> Result<()> {
        let t = self.picture(to)?;
        let copy = [image_copy(&t.desc, (to.mip, to.layer), to.origin, size, at)];
        let layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let (calls, list) = (self.c.calls(), self.c.list());
        // SAFETY: Both are alive, and the caller placed the rows in the buffer.
        unsafe { calls.cmd_copy_buffer_to_image(list, buffer, t.image.raw, layout, &copy) }
        Ok(())
    }
    fn send(&self, to: TexturePart, size: [u32; 2], row_bytes: u32, bytes: &[u8]) -> Result<()> {
        let d = self.c.d();
        let f = self.picture(to)?.desc.format;
        let (row, rows) = (f.row_bytes(size[0]), f.rows(size[1]));
        let needed = (rows as usize - 1) * row_bytes as usize + row as usize;
        if row_bytes < row || bytes.len() < needed {
            return Err(Error::invalid("fewer bytes than texels"));
        }
        let arena = &mut *lock(&d.turns[self.c.lent.turn].arena);
        let (from, at) = arena.take(&d.gpu, row as u64 * rows as u64, |room, at| {
            room.write_rows(at, row, row_bytes, &bytes[..needed])
        })?;
        self.fill(from, to, size, (at, 0))
    }
}
impl<'r> taktvale_gpu::Copies for Copies<'r> {
    type Commands = Commands<'r>;

    fn write_buffer(&mut self, buffer: Buffer, offset: u64, bytes: &[u8]) {
        let d = self.c.d();
        let done = d.buffers.get(buffer).and_then(|b| {
            let size = bytes.len() as u64;
            if offset + size > b.size {
                return Err(Error::invalid("a write past the end of a buffer"));
            }
            if size == 0 {
                return Ok(());
            }
            let arena = &mut *lock(&d.turns[self.c.lent.turn].arena);
            let (from, at) = arena.take(&d.gpu, size, |room, at| room.write(at, bytes))?;
            let copy = [vk::BufferCopy {
                src_offset: at,
                dst_offset: offset,
                size,
            }];
            // SAFETY: Both ranges are inside of their buffers.
            unsafe {
                self.c
                    .calls()
                    .cmd_copy_buffer(self.c.list(), from, b.raw, &copy)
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
        let copy = || {
            let (a, b) = (self.picture(from)?, self.picture(to)?);
            let (src_subresource, z) = slice(&a.desc, from.mip, from.layer);
            let (dst_subresource, z_to) = slice(&b.desc, to.mip, to.layer);
            let copy = [vk::ImageCopy {
                src_subresource,
                src_offset: at(from.origin, z),
                dst_subresource,
                dst_offset: at(to.origin, z_to),
                extent: extent(size),
            }];
            // SAFETY: Both are alive and in these layouts.
            unsafe {
                self.c.calls().cmd_copy_image(
                    self.c.list(),
                    a.image.raw,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    b.image.raw,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &copy,
                )
            }
            Ok(())
        };
        let done = copy();
        self.c.keep(done)
    }
    fn unpack_texture(&mut self, from: BufferImage, to: TexturePart, size: [u32; 2]) {
        let fill = || {
            let buffer = self.c.d().buffers.get(from.buffer)?.raw;
            let f = self.picture(to)?.desc.format;
            if !from.row_bytes.is_multiple_of(f.block_bytes()) {
                return Err(Error::invalid("a row that ends inside of a block"));
            }
            let row = from.row_bytes / f.block_bytes() * f.block()[0];
            self.fill(buffer, to, size, (from.offset, row))
        };
        let done = fill();
        self.c.keep(done)
    }
    fn read_texture(&mut self, from: TexturePart, size: [u32; 2]) -> Result<Readback> {
        let t = self.c.d().textures.get(from.texture)?;
        let part = (from.mip, from.layer);
        self.c
            .copy_out(t.image.raw, &t.desc, part, from.origin, size)
    }
    fn read_buffer(&mut self, from: Buffer, offset: u64, size: u64) -> Result<Readback> {
        let d = self.c.d();
        let b = d.buffers.get(from)?;
        if size == 0 || offset + size > b.size {
            return Err(Error::invalid("a read past the end of a buffer"));
        }
        let room = d.reading(size)?;
        let copy = [vk::BufferCopy {
            src_offset: offset,
            dst_offset: 0,
            size,
        }];
        // SAFETY: Both ranges are inside of their buffers.
        unsafe {
            self.c
                .calls()
                .cmd_copy_buffer(self.c.list(), b.raw, room.raw, &copy)
        }
        Ok(self.c.reading(room, size))
    }
    fn end(mut self) -> Commands<'r> {
        self.c.stop(self.started);
        self.c
    }
}

const DRAWS: vk::PipelineBindPoint = vk::PipelineBindPoint::GRAPHICS;
const COMPUTES: vk::PipelineBindPoint = vk::PipelineBindPoint::COMPUTE;

fn no_pipeline() -> Error {
    Error::invalid("no pipeline is set")
}

impl Commands<'_> {
    fn bind(
        &self,
        point: vk::PipelineBindPoint,
        root: Option<Signature>,
        index: usize,
        group: Group,
    ) -> Result<()> {
        let d = self.d();
        let root = d.signatures.get(root.ok_or_else(no_pipeline)?)?;
        let sets = [d.groups.get(group)?.set];
        if root.groups[index] {
            let (list, layout) = (self.list(), root.layout.raw);
            // SAFETY: The set lives until the group is collected.
            unsafe {
                self.calls()
                    .cmd_bind_descriptor_sets(list, point, layout, index as u32, &sets, &[])
            }
        }
        Ok(())
    }
    fn data(
        &mut self,
        point: vk::PipelineBindPoint,
        root: Option<Signature>,
        bytes: &[u8],
    ) -> Result<()> {
        let d = self.d();
        let root: &Root = d.signatures.get(root.ok_or_else(no_pipeline)?)?;
        if bytes.len() != root.data.bytes() as usize || bytes.is_empty() {
            return Err(Error::invalid("per-draw data of another size"));
        }
        let (list, layout) = (self.list(), root.layout.raw);
        if let DrawData::Range { .. } = root.data {
            let align = d.gpu.known.support.limits.constant_align.max(16) as u64;
            let known = self.page.as_mut().and_then(|p| p.put(bytes, align));
            let (set, at) = match known {
                Some(place) => place,
                None => {
                    let arena = &mut *lock(&d.turns[self.lent.turn].arena);
                    let (layout, old) = (d.range.raw, self.page.take());
                    let page = arena.page(&d.gpu, layout, old, bytes.len() as u64, align)?;
                    self.page.insert(page).put(bytes, align).unwrap()
                }
            };
            // SAFETY: The bytes stay untouched until the submission is done.
            unsafe {
                self.calls().cmd_bind_descriptor_sets(
                    list,
                    point,
                    layout,
                    GROUPS as u32,
                    &[set],
                    &[at],
                )
            }
        } else {
            let stages = inline_stages(root.data);
            // SAFETY: The layout has a range of this size for these stages.
            unsafe {
                self.calls()
                    .cmd_push_constants(list, layout, stages, 0, bytes)
            }
        }
        Ok(())
    }
}

pub struct Raster<'r> {
    c: Commands<'r>,
    started: Option<(u16, u32)>,
    open: bool,
    streams: u32,
    needs: u32,
    root: Option<Signature>,
    area: Rect,
    view: Rect,
    cut: Rect,
}

fn load<C>(l: Load<C>) -> vk::AttachmentLoadOp {
    match l {
        Load::Keep => vk::AttachmentLoadOp::LOAD,
        Load::Clear(_) => vk::AttachmentLoadOp::CLEAR,
        Load::Undefined => vk::AttachmentLoadOp::DONT_CARE,
    }
}
fn store(s: Store) -> vk::AttachmentStoreOp {
    match s {
        Store::Keep => vk::AttachmentStoreOp::STORE,
        Store::Discard => vk::AttachmentStoreOp::DONT_CARE,
    }
}
fn rect(r: Rect) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D {
            x: r.x as i32,
            y: r.y as i32,
        },
        extent: vk::Extent2D {
            width: r.w,
            height: r.h,
        },
    }
}

impl Raster<'_> {
    /// Draws of Vulkan inside of the pass, see `Vulkan::render_pass`. They leave
    /// the pass open. Afterwards the next draw needs a pipeline, groups, data
    /// and streams.
    pub fn native(&mut self, calls: impl FnOnce(&Vulkan, vk::CommandBuffer) -> Result<()>) {
        if !self.open || self.c.notes.fault.is_some() {
            return;
        }
        let done = calls(self.c.d(), self.c.list());
        self.c.keep(done);
        (self.root, self.streams, self.needs) = (None, 0, 0);
        self.viewport_of(self.view);
        self.cut(self.cut)
    }
    fn begin(&mut self, desc: &PassDesc) -> Result<()> {
        let d = self.c.d();
        let target = d.targets.get(desc.target)?;
        let mut key = target.key.clone();
        if key.colors.len() != desc.colors.len() || key.depth.is_some() != desc.depth.is_some() {
            return Err(Error::invalid("the target has other attachments"));
        }
        let mut frame = 0;
        if let Some((surface, chain)) = target.surface {
            let screen = d.screens.get(surface)?;
            if screen.info.chain != chain {
                let why = "the surface has newer images than its target";
                return Err(Error::invalid(why));
            }
            frame = screen.at()?
        }
        let mut clears = vec![];
        for (c, ops) in key.colors.iter_mut().zip(desc.colors) {
            c.1 = Ops {
                load: load(ops.load),
                store: store(ops.store),
            };
            let value = match ops.load {
                Load::Clear(v) => v,
                _ => [0.; 4],
            };
            let color = clear_value(c.0, value);
            clears.push(vk::ClearValue { color })
        }
        if let (Some(depth), Some(ops)) = (&mut key.depth, desc.depth) {
            let unwritten = ops.read_only && ops.store == Store::Keep;
            depth.1 = Ops {
                load: load(ops.load),
                store: if unwritten {
                    d.gpu.store_unwritten()
                } else {
                    store(ops.store)
                },
            };
            if key.shared.is_some() && !ops.read_only {
                return Err(Error::invalid("a pass writes the depth that is its input"));
            }
            depth.2 = ops.read_only;
            let depth = match ops.load {
                Load::Clear(v) => v,
                _ => 0.,
            };
            let depth_stencil = vk::ClearDepthStencilValue { depth, stencil: 0 };
            clears.push(vk::ClearValue { depth_stencil })
        }
        let whole = Rect::of(target.size);
        self.area = desc.area.unwrap_or(whole);
        let info = vk::RenderPassBeginInfo::default()
            .render_pass(d.gpu.pass(&key)?)
            .framebuffer(target.frames[frame].raw)
            .render_area(rect(self.area))
            .clear_values(&clears);
        let (calls, list) = (self.c.calls(), self.c.list());
        // SAFETY: The attachments outlive the submission.
        unsafe { calls.cmd_begin_render_pass(list, &info, vk::SubpassContents::INLINE) }
        self.open = true;
        (self.view, self.cut) = (whole, self.area);
        self.viewport_of(whole);
        self.cut(self.area);
        Ok(())
    }
    /// Upside down, so that the clip space has its y axis up.
    fn viewport_of(&self, r: Rect) {
        let v = [vk::Viewport {
            x: r.x as f32,
            y: (r.y + r.h) as f32,
            width: r.w as f32,
            height: -(r.h as f32),
            min_depth: 0.,
            max_depth: 1.,
        }];
        // SAFETY: The list copies the structure.
        unsafe { self.c.calls().cmd_set_viewport(self.c.list(), 0, &v) }
    }
    fn cut(&self, r: Rect) {
        // SAFETY: The list copies the structure.
        unsafe { self.c.calls().cmd_set_scissor(self.c.list(), 0, &[rect(r)]) }
    }
    fn ready(&mut self) -> bool {
        if !self.open || self.c.notes.fault.is_some() {
            return false;
        }
        if self.root.is_none() {
            self.c.keep(Err(no_pipeline()));
            return false;
        }
        let all = self.needs & !self.streams == 0;
        if !all {
            self.c
                .keep(Err(Error::invalid("a stream without a buffer")))
        }
        all
    }
    fn indirect(&mut self, args: Buffer, offset: u64, count: u32, indexed: bool) {
        if !self.ready() {
            return;
        }
        let d = self.c.d();
        let done = d.buffers.get(args).map(|b| {
            let (calls, list) = (self.c.calls(), self.c.list());
            let stride = if indexed {
                DrawIndexedArgs::BYTES
            } else {
                DrawArgs::BYTES
            };
            let at_once = d.gpu.known.features.multi_draw_indirect == vk::TRUE;
            let (calls_of, each) = if at_once { (1, count) } else { (count, 1) };
            for i in 0..calls_of {
                let at = offset + i as u64 * stride;
                // SAFETY: The buffer holds `count` commands.
                unsafe {
                    if indexed {
                        calls.cmd_draw_indexed_indirect(list, b.raw, at, each, stride as u32)
                    } else {
                        calls.cmd_draw_indirect(list, b.raw, at, each, stride as u32)
                    }
                }
            }
        });
        self.c.keep(done)
    }
}

impl<'r> taktvale_gpu::Raster for Raster<'r> {
    type Commands = Commands<'r>;

    fn pipeline(&mut self, pipeline: Pipeline) {
        let done = self.c.d().pipelines.get(pipeline).map(|p| {
            // SAFETY: Pipelines live as long as the device.
            unsafe {
                self.c
                    .calls()
                    .cmd_bind_pipeline(self.c.list(), DRAWS, p.program.raw)
            }
            (self.root, self.needs) = (Some(p.signature), (1 << p.streams) - 1)
        });
        self.c.keep(done)
    }
    fn group(&mut self, index: usize, group: Group) {
        let done = self.c.bind(DRAWS, self.root, index, group);
        self.c.keep(done)
    }
    fn data(&mut self, bytes: &[u8]) {
        let done = self.c.data(DRAWS, self.root, bytes);
        self.c.keep(done)
    }
    fn vertices(&mut self, stream: usize, buffer: Buffer, offset: u64) {
        let done = self.c.d().buffers.get(buffer).and_then(|b| {
            if stream >= STREAMS || offset >= b.size {
                return Err(Error::invalid("a stream past the end of its buffer"));
            }
            let (calls, list) = (self.c.calls(), self.c.list());
            // SAFETY: The buffer outlives the submission.
            unsafe { calls.cmd_bind_vertex_buffers(list, stream as u32, &[b.raw], &[offset]) }
            self.streams |= 1 << stream;
            Ok(())
        });
        self.c.keep(done)
    }
    fn indices(&mut self, buffer: Buffer, offset: u64, format: IndexFormat) {
        let done = self.c.d().buffers.get(buffer).map(|b| {
            let kind = match format {
                IndexFormat::U16 => vk::IndexType::UINT16,
                IndexFormat::U32 => vk::IndexType::UINT32,
            };
            let (calls, list) = (self.c.calls(), self.c.list());
            // SAFETY: The buffer outlives the submission.
            unsafe { calls.cmd_bind_index_buffer(list, b.raw, offset, kind) }
        });
        self.c.keep(done)
    }
    fn viewport(&mut self, area: Rect) {
        self.view = area;
        self.viewport_of(area)
    }
    fn scissor(&mut self, r: Rect) {
        let a = self.area;
        let (x, y) = (r.x.max(a.x), r.y.max(a.y));
        self.cut = Rect {
            x,
            y,
            w: (r.x + r.w).min(a.x + a.w).saturating_sub(x),
            h: (r.y + r.h).min(a.y + a.h).saturating_sub(y),
        };
        self.cut(self.cut)
    }
    fn draw(&mut self, v: Range<u32>, i: Range<u32>) {
        if self.ready() {
            let (vertices, instances) = (v.end - v.start, i.end - i.start);
            let (calls, list) = (self.c.calls(), self.c.list());
            // SAFETY: The caller stays inside of the streams.
            unsafe { calls.cmd_draw(list, vertices, instances, v.start, i.start) }
        }
    }
    fn draw_indexed(&mut self, n: Range<u32>, base: i32, i: Range<u32>) {
        if self.ready() {
            let (indices, instances) = (n.end - n.start, i.end - i.start);
            let (calls, list) = (self.c.calls(), self.c.list());
            // SAFETY: As above.
            unsafe { calls.cmd_draw_indexed(list, indices, instances, n.start, base, i.start) }
        }
    }
    fn draw_indirect(&mut self, args: Buffer, offset: u64, count: u32) {
        self.indirect(args, offset, count, false)
    }
    fn draw_indexed_indirect(&mut self, args: Buffer, offset: u64, count: u32) {
        self.indirect(args, offset, count, true)
    }
    fn end(mut self) -> Commands<'r> {
        if self.open {
            // SAFETY: The pass was begun on this list.
            unsafe { self.c.calls().cmd_end_render_pass(self.c.list()) }
        }
        self.c.stop(self.started);
        self.c
    }
}

pub struct Compute<'r> {
    c: Commands<'r>,
    started: Option<(u16, u32)>,
    root: Option<Signature>,
}
impl<'r> taktvale_gpu::Compute for Compute<'r> {
    type Commands = Commands<'r>;

    fn pipeline(&mut self, pipeline: ComputePipeline) {
        let done = self.c.d().computes.get(pipeline).map(|p| {
            // SAFETY: Pipelines live as long as the device.
            unsafe {
                self.c
                    .calls()
                    .cmd_bind_pipeline(self.c.list(), COMPUTES, p.program.raw)
            }
            self.root = Some(p.signature)
        });
        self.c.keep(done)
    }
    fn group(&mut self, index: usize, group: Group) {
        let done = self.c.bind(COMPUTES, self.root, index, group);
        self.c.keep(done)
    }
    fn data(&mut self, bytes: &[u8]) {
        let done = self.c.data(COMPUTES, self.root, bytes);
        self.c.keep(done)
    }
    fn dispatch(&mut self, [x, y, z]: [u32; 3]) {
        if self.c.notes.fault.is_none() && self.root.is_some() {
            // SAFETY: The groups bind everything the shader reaches.
            unsafe { self.c.calls().cmd_dispatch(self.c.list(), x, y, z) }
        }
    }
    fn dispatch_indirect(&mut self, args: Buffer, offset: u64) {
        if self.c.notes.fault.is_none() && self.root.is_some() {
            let done = self.c.d().buffers.get(args).map(|b| {
                let (calls, list) = (self.c.calls(), self.c.list());
                // SAFETY: The buffer holds the three words.
                unsafe { calls.cmd_dispatch_indirect(list, b.raw, offset) }
            });
            self.c.keep(done)
        }
    }
    fn end(mut self) -> Commands<'r> {
        self.c.stop(self.started);
        self.c
    }
}
