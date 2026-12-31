use crate::{
    NullDevice, loader,
    record::{Op, RasterPass},
    state::*,
};
use std::ops::Range;
use taktvale_gpu::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Work {
    Copies,
    Raster,
    Compute,
    Native,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pass {
    pub name: String,
    pub work: Work,
    pub timer: Option<u16>,
    pub draws: u32,
    pub instances: u64,
    pub elements: u64,
    /// Attachment bytes a tile GPU moves in and out of its tile memory.
    pub loaded: u64,
    pub stored: u64,
    pub uploaded: u64,
    /// Only with `Config::keep_bytes`.
    pub sent: Vec<Sent>,
}

/// `into` is empty for per-draw data.
#[derive(Clone, PartialEq, Debug)]
pub struct Sent {
    pub into: String,
    pub offset: u64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Frame {
    pub submission: Submission,
    pub passes: Vec<Pass>,
    pub barriers: u32,
    pub stops: u32,
    pub created: Created,
}

impl Frame {
    pub fn uploaded(&self) -> u64 {
        self.passes.iter().map(|p| p.uploaded).sum()
    }
    pub fn traffic(&self) -> u64 {
        self.passes.iter().map(|p| p.loaded + p.stored).sum()
    }
}

struct Active {
    pass: Pass,
    size: [u32; 2],
    area: Rect,
    samples: u32,
    colors: Vec<Format>,
    depth: Option<(Format, bool)>,
    attached: Option<Texture>,
    inputs: Vec<Option<Texture>>,
    pipeline: Option<PipelineObject>,
    compute: Option<ComputeObject>,
    groups: [Option<Group>; GROUPS],
    data: Option<usize>,
    vertices: Vec<Option<(Buffer, u64)>>,
    indices: Option<(Buffer, u64, IndexFormat)>,
    wrote: Vec<Wrote>,
    filled: Vec<Filled>,
}

enum Filled {
    Buffer(Buffer, Range<u64>),
    Texture(Texture, [u32; 2], Rect),
}
impl Filled {
    fn meets(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Buffer(a, x), Self::Buffer(b, y)) => {
                a == b && x.start < y.end && y.start < x.end
            }
            (Self::Texture(a, i, x), Self::Texture(b, j, y)) => {
                let apart =
                    x.x >= y.x + y.w || y.x >= x.x + x.w || x.y >= y.y + y.h || y.y >= x.y + x.h;
                a == b && i == j && !apart
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Wrote {
    Buffer(Buffer),
    Texture(Texture, usize),
}

pub(crate) struct Checker<'a> {
    device: &'a mut NullDevice,
    before: Option<States>,
    frame: Frame,
    uploaded: u64,
    active: Option<Active>,
}

impl Drop for Checker<'_> {
    fn drop(&mut self) {
        if let Some(before) = self.before.take() {
            self.device.states = before
        }
    }
}

const TEXTURE_USES: [(Access, TextureUse); 11] = [
    (Access::SAMPLED_VERTEX, TextureUse::SAMPLED),
    (Access::SAMPLED_FRAGMENT, TextureUse::SAMPLED),
    (Access::SAMPLED_COMPUTE, TextureUse::SAMPLED),
    (Access::PIXEL_INPUT, TextureUse::PIXEL_INPUT),
    (Access::COLOR, TextureUse::COLOR),
    (Access::RESOLVE, TextureUse::COLOR),
    (Access::DEPTH_WRITE, TextureUse::DEPTH),
    (Access::DEPTH_READ, TextureUse::DEPTH),
    (Access::COPY_SOURCE, TextureUse::COPY_SOURCE),
    (Access::COPY_TARGET, TextureUse::COPY_TARGET),
    (Access::STORAGE_WRITE, TextureUse::STORAGE_WRITE),
];
const BUFFER_USES: [(Access, BufferUse); 10] = [
    (Access::CONSTANT, BufferUse::CONSTANT),
    (Access::STORAGE_VERTEX, BufferUse::STORAGE),
    (Access::STORAGE_FRAGMENT, BufferUse::STORAGE),
    (Access::STORAGE_COMPUTE, BufferUse::STORAGE),
    (Access::STORAGE_WRITE, BufferUse::STORAGE_WRITE),
    (Access::VERTEX, BufferUse::VERTEX),
    (Access::INDEX, BufferUse::INDEX),
    (Access::INDIRECT, BufferUse::INDIRECT),
    (Access::COPY_SOURCE, BufferUse::COPY_SOURCE),
    (Access::COPY_TARGET, BufferUse::COPY_TARGET),
];

fn check_access(
    name: &str,
    access: Access,
    texture: bool,
    known: Access,
    fits: bool,
) -> Result<()> {
    if access.is_empty() || !access.is_valid(texture) || !known.contains(access) {
        return Err(Error::invalid(format!("{name} cannot be in {access:?}")));
    }
    if !fits {
        return Err(Error::invalid(format!(
            "{name} was not made for {access:?}"
        )));
    }
    Ok(())
}
pub(crate) fn check_texture_uses(name: &str, access: Access, given: TextureUse) -> Result<()> {
    let known = TEXTURE_USES.iter().fold(Access::EXTERNAL, |a, u| a | u.0);
    let fits = TEXTURE_USES
        .iter()
        .all(|u| !access.contains(u.0) || given.contains(u.1));
    check_access(name, access, true, known, fits)
}
pub(crate) fn check_buffer_uses(name: &str, access: Access, given: BufferUse) -> Result<()> {
    let known = BUFFER_USES.iter().fold(Access::EXTERNAL, |a, u| a | u.0);
    let fits = BUFFER_USES
        .iter()
        .all(|u| !access.contains(u.0) || given.contains(u.1));
    check_access(name, access, false, known, fits)
}

fn step(name: &str, part: &mut Part, before: Access, after: Access) -> Result<()> {
    if part.access != before {
        return Err(Error::invalid(format!(
            "{name} is in {:?}, not {before:?}",
            part.access
        )));
    }
    if before == after && !after.writes() {
        return Err(Error::invalid(format!("{name} is already in {after:?}")));
    }
    let defined = part.defined && !before.is_empty();
    *part = Part {
        access: after,
        defined,
        written: false,
    };
    Ok(())
}

fn ready(name: &str, part: &Part, access: Access, content: bool) -> Result<()> {
    if !part.access.contains(access) {
        return Err(Error::invalid(format!(
            "{name} is in {:?}, not {access:?}",
            part.access
        )));
    }
    if part.written {
        return Err(Error::invalid(format!(
            "{name} was written by an earlier pass and no barrier followed"
        )));
    }
    if content && !part.defined {
        return Err(Error::invalid(format!(
            "{name} is read before anything wrote it"
        )));
    }
    Ok(())
}

fn inside(area: Rect, whole: Rect) -> Result<()> {
    if !area.within(whole) || area.w == 0 || area.h == 0 {
        return Err(Error::invalid(format!("{area:?} is not inside {whole:?}")));
    }
    Ok(())
}

impl<'a> Checker<'a> {
    pub fn new(device: &'a mut NullDevice) -> Self {
        let before = Some(device.states.clone());
        Self {
            device,
            before,
            frame: Frame::default(),
            uploaded: 0,
            active: None,
        }
    }

    pub fn run(&mut self, op: Op) -> Result<()> {
        let done = self.step(op);
        done.map_err(|e| {
            let Some(active) = &self.active else { return e };
            let e = match (&active.pipeline, &active.compute) {
                (Some(p), _) => e.at(&p.name),
                (_, Some(p)) => e.at(&p.name),
                _ => e,
            };
            e.at(&active.pass.name)
        })
    }

    fn step(&mut self, op: Op) -> Result<()> {
        match op {
            Op::Barriers(barriers) => {
                for b in &barriers {
                    self.barrier(b).map_err(|e| e.at("barrier"))?
                }
                self.frame.barriers += barriers.len() as u32;
                self.frame.stops += u32::from(!barriers.is_empty());
                Ok(())
            }
            Op::Acquire(surface) => {
                self.device.states.surfaces.insert(surface, Part::NEW);
                Ok(())
            }
            Op::Copies { name, timer } => self.open(name, Work::Copies, timer),
            Op::Compute { name, timer } => self.open(name, Work::Compute, timer),
            Op::Raster(desc) => {
                self.open(desc.name.clone(), Work::Raster, desc.timer)?;
                self.open_raster(&desc)
            }
            Op::Native { name, timer } => {
                self.open(name, Work::Native, timer)?;
                self.touch();
                self.close();
                Ok(())
            }
            Op::NativeDraws => {
                let active = self.active();
                active.pipeline = None;
                (active.groups, active.data) = ([None; GROUPS], None);
                (active.vertices, active.indices) = (vec![], None);
                Ok(())
            }
            Op::End => {
                self.close();
                Ok(())
            }
            Op::WriteBuffer {
                buffer,
                offset,
                len,
                words,
                kept,
            } => {
                if offset % 4 != 0 || len % 4 != 0 {
                    return Err(Error::invalid("buffer copies are whole 4 byte words"));
                }
                self.need_buffer(buffer, Access::COPY_TARGET, offset + len, false)?;
                if let (Some(bytes), Some(known)) =
                    (words, self.device.states.indirect.get_mut(&buffer))
                {
                    loader::note_words(known, offset, &bytes)
                }
                self.wrote(Wrote::Buffer(buffer));
                self.fill(Filled::Buffer(buffer, offset..offset + len))?;
                let name = &self.device.buffers.get(buffer)?.name;
                self.sent(name.clone(), offset, kept);
                self.upload(len, len)
            }
            Op::WriteTexture {
                to,
                size,
                row_bytes,
                len,
                kept,
            } => {
                let t = self.device.textures.get(to.texture)?;
                let (rows, row) = t.region(to.mip, to.layer, to.origin, size)?;
                loader::check_rows(rows, row, row_bytes, len)?;
                let name = t.name.clone();
                self.sent(name, 0, kept);
                self.upload(
                    rows as u64 * row as u64,
                    rows as u64 * row.next_multiple_of(256) as u64,
                )?;
                self.write_part(&to, size)
            }
            Op::UnpackTexture { from, to, size } => {
                let t = self.device.textures.get(to.texture)?;
                let (rows, row) = t.region(to.mip, to.layer, to.origin, size)?;
                let l = &self.device.support.limits;
                if !from.offset.is_multiple_of(l.copy_offset_align as u64)
                    || !from.row_bytes.is_multiple_of(l.copy_row_align)
                    || from.row_bytes < row
                {
                    return Err(Error::invalid(format!(
                        "an image at {} with rows of {} bytes, aligned to {} and {}",
                        from.offset, from.row_bytes, l.copy_offset_align, l.copy_row_align
                    )));
                }
                let end = from.offset + from.row_bytes as u64 * (rows as u64 - 1) + row as u64;
                self.need_buffer(from.buffer, Access::COPY_SOURCE, end, true)?;
                self.write_part(&to, size)
            }
            Op::CopyTexture { from, to, size } => {
                let source = self.read_part(&from, size)?;
                let target = self.device.textures.get(to.texture)?;
                target.region(to.mip, to.layer, to.origin, size)?;
                if source != target.format {
                    let target = target.format;
                    return Err(Error::invalid(format!(
                        "a copy keeps the format, {source:?} is not {target:?}"
                    )));
                }
                self.write_part(&to, size)
            }
            Op::ReadTexture { from, size } => self.read_part(&from, size).map(|_| ()),
            Op::ReadBuffer { from, offset, size } => {
                if offset % 4 != 0 || size % 4 != 0 || size == 0 {
                    return Err(Error::invalid("buffer copies are whole 4 byte words"));
                }
                self.need_buffer(from, Access::COPY_SOURCE, offset + size, true)
            }
            Op::Pipeline(pipeline) => self.set_pipeline(pipeline),
            Op::ComputePipeline(pipeline) => {
                let next = self.device.compute.get(pipeline)?.clone();
                let active = self.active();
                if active
                    .compute
                    .as_ref()
                    .is_none_or(|p| p.signature != next.signature)
                {
                    (active.groups, active.data) = ([None; GROUPS], None)
                }
                active.compute = Some(next);
                Ok(())
            }
            Op::Group(index, group) => {
                self.device.groups.get(group)?;
                if self
                    .signature()?
                    .groups
                    .get(index)
                    .copied()
                    .flatten()
                    .is_none()
                {
                    return Err(Error::invalid(format!(
                        "the signature has no group {index}"
                    )));
                }
                self.active().groups[index] = Some(group);
                Ok(())
            }
            Op::Data(len, kept) => {
                self.sent(String::new(), 0, kept);
                let ranged = matches!(self.signature()?.data, DrawData::Range { .. });
                self.active().data = Some(len);
                if ranged {
                    self.upload(len as u64, len.next_multiple_of(256) as u64)
                } else {
                    Ok(())
                }
            }
            Op::Vertices(stream, buffer, offset) => {
                if offset % 4 != 0 {
                    return Err(Error::invalid("vertex offsets are multiples of 4"));
                }
                let vertices = &mut self.active().vertices;
                if vertices.len() <= stream {
                    vertices.resize(stream + 1, None)
                }
                vertices[stream] = Some((buffer, offset));
                Ok(())
            }
            Op::Indices(buffer, offset, format) => {
                if offset % format.bytes() != 0 {
                    return Err(Error::invalid("indices start at a multiple of their size"));
                }
                self.active().indices = Some((buffer, offset, format));
                Ok(())
            }
            Op::Viewport(area) => inside(area, Rect::of(self.active().size)),
            Op::Scissor(area) => inside(area, self.active().area),
            Op::Draw {
                vertices,
                instances,
            } => {
                self.check_draw(Some(&vertices), Some(&instances))?;
                self.count(1, vertices.len() as u64, instances.len() as u64);
                Ok(())
            }
            Op::DrawIndexed { indices, instances } => {
                self.check_draw(None, Some(&instances))?;
                self.check_indices(indices.end)?;
                self.count(1, indices.len() as u64, instances.len() as u64);
                Ok(())
            }
            Op::DrawIndirect {
                args,
                offset,
                count,
                indexed,
            } => self.draw_indirect(args, offset, count, indexed),
            Op::Dispatch(groups) => {
                self.check_dispatch()?;
                for n in groups {
                    within(
                        "compute_groups",
                        n as u64,
                        self.device.support.limits.compute_groups as u64,
                    )?
                }
                self.count(1, groups.iter().map(|&n| n as u64).product(), 1);
                Ok(())
            }
            Op::DispatchIndirect { args, offset } => {
                self.check_dispatch()?;
                self.check_args(args, offset, 12)?;
                self.count(1, 0, 1);
                Ok(())
            }
        }
    }

    pub fn submit(&mut self) -> Result<Submission> {
        if let Some((s, _)) = self.device.states.surfaces.iter().find(|(_, p)| !p.defined) {
            return Err(Error::invalid(format!(
                "{s:?} was acquired but nothing drew into it"
            )));
        }
        self.before = None;
        let device = &mut *self.device;
        device.states.surfaces.clear();
        device.submitted.0 += 1;
        let mut frame = std::mem::take(&mut self.frame);
        frame.submission = device.submitted;
        frame.created = device.take_created();
        if device.support.caps.timing {
            let spans = frame
                .passes
                .iter()
                .filter_map(|p| Some((p.timer?, 0.)))
                .collect();
            device.times.push(Timings {
                submission: device.submitted,
                total: 0.,
                spans,
            })
        }
        device.frames.push(frame);
        Ok(device.submitted)
    }

    fn active(&mut self) -> &mut Active {
        self.active
            .as_mut()
            .expect("the types put this call inside a pass")
    }
    fn open(&mut self, name: String, work: Work, timer: Option<u16>) -> Result<()> {
        let pass = Pass {
            name,
            work,
            timer,
            draws: 0,
            instances: 0,
            elements: 0,
            loaded: 0,
            stored: 0,
            uploaded: 0,
            sent: vec![],
        };
        self.active = Some(Active {
            pass,
            size: [0, 0],
            area: Rect::of([0, 0]),
            samples: 1,
            colors: vec![],
            depth: None,
            attached: None,
            inputs: vec![],
            pipeline: None,
            compute: None,
            groups: [None; GROUPS],
            data: None,
            vertices: vec![],
            indices: None,
            wrote: vec![],
            filled: vec![],
        });
        if timer.is_some() && !self.device.support.caps.timing {
            return Err(Error::unsupported("timing"));
        }
        Ok(())
    }
    fn close(&mut self) {
        let Some(active) = self.active.take() else {
            return;
        };
        let states = &mut self.device.states;
        for w in active.wrote {
            match w {
                Wrote::Buffer(b) => states.buffers.get_mut(&b).unwrap().written = true,
                Wrote::Texture(t, part) => {
                    states.textures.get_mut(&t).unwrap()[part].written = true
                }
            }
        }
        self.frame.passes.push(active.pass)
    }
    // Nobody knows what native calls wrote. What they may have written holds
    // something afterwards, and what was handed to them waits for a barrier.
    fn touch(&mut self) {
        let states = &mut self.device.states;
        let note = |p: &mut Part| {
            let handed = p.access == Access::EXTERNAL;
            let open = handed || p.access == Access::STORAGE_WRITE;
            p.defined |= open;
            p.written |= handed;
            open
        };
        for (buffer, part) in &mut states.buffers {
            if note(part)
                && let Some(words) = states.indirect.get_mut(buffer)
            {
                *words = None
            }
        }
        for part in states.textures.values_mut().flatten() {
            note(part);
        }
    }
    fn wrote(&mut self, what: Wrote) {
        if let Wrote::Buffer(b) = what {
            self.device.states.buffers.get_mut(&b).unwrap().defined = true
        }
        let wrote = &mut self.active().wrote;
        if !wrote.contains(&what) {
            wrote.push(what)
        }
    }
    fn sent(&mut self, into: String, offset: u64, bytes: Option<Vec<u8>>) {
        if let Some(bytes) = bytes {
            self.active().pass.sent.push(Sent {
                into,
                offset,
                bytes,
            })
        }
    }
    fn count(&mut self, commands: u32, elements: u64, instances: u64) {
        let pass = &mut self.active().pass;
        pass.draws += commands;
        pass.instances += instances;
        pass.elements += elements * instances;
    }
    fn upload(&mut self, bytes: u64, taken: u64) -> Result<()> {
        self.uploaded += taken.next_multiple_of(256);
        within(
            "upload_bytes",
            self.uploaded,
            self.device.support.limits.upload_bytes,
        )?;
        self.active().pass.uploaded += bytes;
        Ok(())
    }

    fn barrier(&mut self, barrier: &Barrier) -> Result<()> {
        match *barrier {
            Barrier::Buffer {
                buffer,
                before,
                after,
            } => {
                let b = self.device.buffers.get(buffer)?;
                check_buffer_uses(&b.name, after, b.uses)?;
                step(
                    &b.name,
                    self.device.states.buffers.get_mut(&buffer).unwrap(),
                    before,
                    after,
                )
            }
            Barrier::Texture {
                texture,
                mips,
                layers,
                before,
                after,
            } => {
                let t = self.device.textures.get(texture)?;
                t.holds(mips, layers)?;
                check_texture_uses(&t.name, after, t.uses)?;
                if self.device.states.alive.get(&texture) == Some(&false) {
                    return Err(Error::invalid(format!(
                        "{} has not begun or its memory was taken",
                        t.name
                    )));
                }
                let parts = self.device.states.textures.get_mut(&texture).unwrap();
                for i in t.parts(mips, layers) {
                    step(
                        &format!("{} part {i}", t.name),
                        &mut parts[i],
                        before,
                        after,
                    )?
                }
                Ok(())
            }
            Barrier::Begin {
                texture,
                before,
                others,
                after,
            } => self.begin(texture, before, others, after),
        }
    }
    fn begin(
        &mut self,
        texture: Texture,
        before: Access,
        others: Access,
        after: Access,
    ) -> Result<()> {
        let t = self.device.textures.get(texture)?;
        check_texture_uses(&t.name, after, t.uses)?;
        let states = &mut self.device.states;
        if !states.alive.contains_key(&texture) {
            return Err(Error::invalid(format!("{} is no transient", t.name)));
        }
        let own = states.textures[&texture][0].access;
        if own != before {
            return Err(Error::invalid(format!(
                "{} is in {own:?}, not {before:?}",
                t.name
            )));
        }
        for share in &t.shares {
            if states.alive.get(share) != Some(&true) {
                continue;
            }
            let last = states.textures[share][0].access;
            if !others.contains(last) {
                return Err(Error::invalid(format!(
                    "{} takes memory still used as {last:?}",
                    t.name
                )));
            }
            states.alive.insert(*share, false);
        }
        states.alive.insert(texture, true);
        states.textures.insert(
            texture,
            vec![Part {
                access: after,
                defined: false,
                written: false,
            }],
        );
        Ok(())
    }

    fn need(&self, texture: Texture, part: usize, access: Access, content: bool) -> Result<()> {
        let t = self.device.textures.get(texture)?;
        if self.device.states.alive.get(&texture) == Some(&false) {
            return Err(Error::invalid(format!(
                "{} has not begun or its memory was taken",
                t.name
            )));
        }
        ready(
            &format!("{} part {part}", t.name),
            &self.device.states.textures[&texture][part],
            access,
            content,
        )
    }
    fn need_buffer(&self, buffer: Buffer, access: Access, end: u64, content: bool) -> Result<()> {
        let b = self.device.buffers.get(buffer)?;
        ready(
            &b.name,
            &self.device.states.buffers[&buffer],
            access,
            content,
        )?;
        if end > b.size {
            return Err(Error::invalid(format!(
                "{} holds {} bytes, {end} are used",
                b.name, b.size
            )));
        }
        Ok(())
    }
    fn fill(&mut self, now: Filled) -> Result<()> {
        let filled = &mut self.active().filled;
        if filled.iter().any(|f| f.meets(&now)) {
            return Err(Error::invalid(
                "two copies of one pass write the same place",
            ));
        }
        filled.push(now);
        Ok(())
    }
    fn write_part(&mut self, to: &TexturePart, size: [u32; 2]) -> Result<()> {
        let t = self.device.textures.get(to.texture)?;
        let volume = matches!(t.shape, Shape::Volume { .. });
        let part = t.part(to.mip, if volume { 0 } else { to.layer });
        let slices = if volume { t.desc().slices(to.mip) } else { 1 };
        let whole = Rect::of(t.desc().mip_size(to.mip));
        self.need(to.texture, part, Access::COPY_TARGET, false)?;
        let [x, y] = to.origin;
        let [w, h] = size;
        self.fill(Filled::Texture(
            to.texture,
            [to.mip, to.layer],
            Rect { x, y, w, h },
        ))?;
        let texels = |r: &Rect| r.w as u64 * r.h as u64;
        let covered = self.active().filled.iter().map(|f| match f {
            Filled::Texture(texture, [mip, layer], area)
                if (*texture, *mip) == (to.texture, to.mip) && (volume || *layer == to.layer) =>
            {
                texels(area)
            }
            _ => 0,
        });
        let all = covered.sum::<u64>() == texels(&whole) * slices as u64;
        self.device.states.textures.get_mut(&to.texture).unwrap()[part].defined |= all;
        self.wrote(Wrote::Texture(to.texture, part));
        Ok(())
    }
    fn read_part(&mut self, from: &TexturePart, size: [u32; 2]) -> Result<Format> {
        let t = self.device.textures.get(from.texture)?;
        t.region(from.mip, from.layer, from.origin, size)?;
        let layer = if matches!(t.shape, Shape::Volume { .. }) {
            0
        } else {
            from.layer
        };
        self.need(
            from.texture,
            t.part(from.mip, layer),
            Access::COPY_SOURCE,
            true,
        )?;
        Ok(t.format)
    }

    fn attach(
        &mut self,
        view: ColorView,
        access: Access,
        ops: ColorOps,
        texels: u64,
    ) -> Result<()> {
        let (format, _, samples) = self.device.color(view)?;
        let bytes = texels * format.block_bytes() as u64 * samples as u64;
        let pass = &mut self.active().pass;
        pass.loaded += if ops.load == Load::Keep { bytes } else { 0 };
        pass.stored += if ops.store == Store::Keep { bytes } else { 0 };
        let defined = ops.store == Store::Keep;
        match view {
            ColorView::Texture {
                texture,
                mip,
                layer,
            } => {
                let t = self.device.textures.get(texture)?;
                if t.on_tile && (ops.load == Load::Keep || ops.store == Store::Keep) {
                    return Err(Error::invalid(format!(
                        "{} has no memory to load or store",
                        t.name
                    )));
                }
                let part = t.part(mip, layer);
                self.need(texture, part, access, ops.load == Load::Keep)?;
                self.device.states.textures.get_mut(&texture).unwrap()[part].defined = defined;
                self.wrote(Wrote::Texture(texture, part));
            }
            ColorView::Surface(surface) => {
                let part = self.device.states.surfaces.get_mut(&surface);
                let part =
                    part.ok_or_else(|| Error::invalid(format!("{surface:?} was not acquired")))?;
                if ops.load == Load::Keep && !part.defined {
                    return Err(Error::invalid(format!("{surface:?} holds nothing yet")));
                }
                part.defined = defined
            }
        }
        Ok(())
    }
    fn open_raster(&mut self, desc: &RasterPass) -> Result<()> {
        let target = self.device.targets.get(desc.target)?.clone();
        for (surface, chain) in &target.chains {
            if self.device.surfaces.get(*surface)?.info.chain != *chain {
                let why = format!("{} is older than the images of its surface", target.name);
                return Err(Error::invalid(why));
            }
        }
        let size = self.device.target_size(&target)?;
        let whole = Rect::of(size);
        let area = desc.area.unwrap_or(whole);
        inside(area, whole)?;
        if desc.colors.len() != target.colors.len()
            || desc.depth.is_some() != target.depth.is_some()
        {
            return Err(Error::invalid(format!(
                "{} has other attachments",
                target.name
            )));
        }
        let keeps = desc.colors.iter().all(|c| c.load == Load::Keep)
            && desc.depth.is_none_or(|d| d.load == Load::Keep);
        if area != whole && (!keeps || !target.resolves.is_empty()) {
            return Err(Error::invalid(
                "a pass with an area keeps what every attachment holds and resolves nothing",
            ));
        }
        let texels = area.w as u64 * area.h as u64;
        let colors = target
            .colors
            .iter()
            .map(|v| Ok(self.device.color(*v)?.0))
            .collect::<Result<_>>()?;
        let active = self.active();
        (active.size, active.area) = (size, area);
        (active.samples, active.colors) = (target.samples, colors);
        for (view, ops) in target.colors.iter().zip(&desc.colors) {
            self.attach(*view, Access::COLOR, *ops, texels)?
        }
        for view in target.resolves.iter().flatten() {
            self.attach(
                *view,
                Access::RESOLVE,
                ColorOps {
                    load: Load::Undefined,
                    store: Store::Keep,
                },
                texels,
            )?
        }
        if let (Some(view), Some(ops)) = (target.depth, desc.depth) {
            self.attach_depth(view, ops, texels)?
        }
        for texture in target.inputs.iter().flatten() {
            self.need(*texture, 0, Access::PIXEL_INPUT, true)?
        }
        self.active().inputs = target.inputs;
        Ok(())
    }
    fn attach_depth(&mut self, view: DepthView, ops: DepthOps, texels: u64) -> Result<()> {
        let t = self.device.textures.get(view.texture)?;
        if t.on_tile && (ops.load == Load::Keep || ops.store == Store::Keep) {
            return Err(Error::invalid(format!(
                "{} has no memory to load or store",
                t.name
            )));
        }
        if ops.read_only && ops.load != Load::Keep {
            return Err(Error::invalid(
                "a read only depth attachment keeps its content",
            ));
        }
        let (format, part) = (t.format, t.part(0, view.layer));
        let bytes = texels * format.block_bytes() as u64 * t.samples as u64;
        let access = if ops.read_only {
            Access::DEPTH_READ
        } else {
            Access::DEPTH_WRITE
        };
        self.need(view.texture, part, access, ops.load == Load::Keep)?;
        let active = self.active();
        active.depth = Some((format, ops.read_only));
        active.attached = Some(view.texture);
        active.pass.loaded += if ops.load == Load::Keep { bytes } else { 0 };
        if !ops.read_only {
            active.pass.stored += if ops.store == Store::Keep { bytes } else { 0 };
            self.wrote(Wrote::Texture(view.texture, part));
            let defined = ops.store == Store::Keep;
            self.device.states.textures.get_mut(&view.texture).unwrap()[part].defined = defined
        }
        Ok(())
    }

    fn set_pipeline(&mut self, pipeline: Pipeline) -> Result<()> {
        let next = self.device.pipelines.get(pipeline)?.clone();
        let active = self.active.as_ref().expect("a raster pass");
        let format = |t: &Option<Texture>| {
            t.map(|t| self.device.textures.get(t).map(|t| t.format))
                .transpose()
        };
        let inputs: Vec<Option<Format>> =
            active.inputs.iter().map(format).collect::<Result<_>>()?;
        let has = Outputs {
            colors: active.colors.clone(),
            depth: active.depth.map(|d| d.0),
            samples: active.samples,
            inputs,
        };
        if has != next.outputs {
            let why = format!("made for {:?}, the pass has {has:?}", next.outputs);
            return Err(Error::invalid(why).at(&next.name));
        }
        if next.depth.is_some_and(|d| d.write) && active.depth.is_some_and(|d| d.1) {
            return Err(Error::invalid("writes depth that the pass only reads").at(&next.name));
        }
        let active = self.active();
        if active
            .pipeline
            .as_ref()
            .is_none_or(|p| p.signature != next.signature)
        {
            (active.groups, active.data) = ([None; GROUPS], None)
        }
        active.pipeline = Some(next);
        Ok(())
    }
    fn signature(&self) -> Result<SignatureObject> {
        let active = self.active.as_ref().expect("an open pass");
        let signature = match active.pass.work {
            Work::Raster => active.pipeline.as_ref().map(|p| p.signature),
            _ => active.compute.as_ref().map(|p| p.signature),
        };
        let signature = signature.ok_or_else(|| Error::invalid("a draw needs a pipeline"))?;
        self.device.signatures.get(signature).cloned()
    }
    fn check_bindings(&mut self) -> Result<()> {
        let signature = self.signature()?;
        let device = &*self.device;
        let active = self.active.as_ref().expect("an open pass");
        let mut wrote = vec![];
        for (i, layout) in signature.groups.iter().enumerate() {
            let Some(layout) = layout else { continue };
            let group =
                active.groups[i].ok_or_else(|| Error::invalid(format!("group {i} is missing")))?;
            let group = device.groups.get(group)?;
            if group.layout != *layout {
                let want = &device.layouts.get(*layout)?.name;
                return Err(Error::invalid(format!(
                    "group {i} is {}, not a {want}",
                    group.name
                )));
            }
            for (slot, resource) in &group.bound {
                self.check_resource(active, slot, resource)
                    .map_err(|e| e.at(&group.name))?;
                match resource {
                    Resource::StorageWrite(r) => wrote.push(Wrote::Buffer(r.buffer)),
                    Resource::TextureWrite(v) => {
                        let parts = device.textures.get(v.texture)?.parts(v.mips, v.layers);
                        wrote.extend(parts.map(|p| Wrote::Texture(v.texture, p)))
                    }
                    _ => {}
                }
            }
        }
        let bytes = signature.data.bytes() as usize;
        if active.data.unwrap_or(0) != bytes {
            let given = active.data;
            return Err(Error::invalid(format!(
                "it takes {bytes} bytes of per-draw data, got {given:?}"
            )));
        }
        for what in wrote {
            let states = &mut self.device.states;
            match what {
                Wrote::Buffer(buffer) => {
                    if let Some(words) = states.indirect.get_mut(&buffer) {
                        *words = None
                    }
                }
                Wrote::Texture(texture, part) => {
                    states.textures.get_mut(&texture).unwrap()[part].defined = true
                }
            }
            self.wrote(what)
        }
        Ok(())
    }
    fn check_resource(&self, active: &Active, slot: &Slot, resource: &Resource) -> Result<()> {
        match (slot.binding, resource) {
            (Binding::PixelInput { input, .. }, Resource::Texture(view)) => {
                if active.inputs.get(input as usize) != Some(&Some(view.texture)) {
                    return Err(Error::invalid(format!(
                        "pixel input {input} is not that input of the target"
                    )));
                }
                self.need(view.texture, 0, Access::PIXEL_INPUT, true)
            }
            (binding, Resource::TextureWrite(view)) => {
                let content = matches!(binding, Binding::TextureWrite { read: true, .. });
                let t = self.device.textures.get(view.texture)?;
                for part in t.parts(view.mips, view.layers) {
                    self.need(view.texture, part, Access::STORAGE_WRITE, content)?
                }
                Ok(())
            }
            (_, Resource::Texture(view)) => {
                let t = self.device.textures.get(view.texture)?;
                for part in t.parts(view.mips, view.layers) {
                    self.need(view.texture, part, Access::sampled(slot.stages), true)?
                }
                if active.attached == Some(view.texture)
                    && !self.device.support.caps.sampled_depth_attachment
                {
                    return Err(Error::unsupported(format!(
                        "{} sampled while it is attached",
                        t.name
                    )));
                }
                Ok(())
            }
            (_, Resource::Constant(r)) => {
                self.need_buffer(r.buffer, Access::CONSTANT, r.offset + r.size, true)
            }
            (_, Resource::Storage(r)) => self.need_buffer(
                r.buffer,
                Access::storage(slot.stages),
                r.offset + r.size,
                true,
            ),
            (_, Resource::StorageWrite(r)) => {
                self.need_buffer(r.buffer, Access::STORAGE_WRITE, r.offset + r.size, false)
            }
        }
    }
    fn check_draw(
        &mut self,
        vertices: Option<&Range<u32>>,
        instances: Option<&Range<u32>>,
    ) -> Result<()> {
        self.check_bindings()?;
        let active = self.active.as_ref().expect("a raster pass");
        let pipeline = active.pipeline.as_ref().expect("a checked pipeline");
        let numbered = pipeline.streams.iter().all(|s| s.rate == Rate::Instance);
        if numbered && instances.is_some() && vertices.is_none_or(|v| v.start != 0) {
            return Err(Error::invalid(
                "a pipeline without a vertex stream draws vertices from 0",
            ));
        }
        for (i, stream) in pipeline.streams.iter().enumerate() {
            let bound = active.vertices.get(i).copied().flatten();
            let (buffer, offset) =
                bound.ok_or_else(|| Error::invalid(format!("vertex stream {i} is missing")))?;
            let end = match stream.rate {
                Rate::Instance => instances.map_or(0, |i| i.end),
                Rate::Vertex => vertices.map_or(0, |v| v.end),
            };
            self.need_buffer(
                buffer,
                Access::VERTEX,
                offset + end as u64 * stream.stride as u64,
                true,
            )?
        }
        Ok(())
    }
    fn check_indices(&self, end: u32) -> Result<()> {
        let indices = self.active.as_ref().and_then(|a| a.indices);
        let (buffer, offset, format) =
            indices.ok_or_else(|| Error::invalid("the index buffer is missing"))?;
        self.need_buffer(
            buffer,
            Access::INDEX,
            offset + end as u64 * format.bytes(),
            true,
        )
    }
    fn check_args(&self, args: Buffer, offset: u64, bytes: u64) -> Result<()> {
        if !offset.is_multiple_of(4) {
            return Err(Error::invalid("indirect commands start at a multiple of 4"));
        }
        self.need_buffer(args, Access::INDIRECT, offset + bytes, true)
    }
    fn check_dispatch(&mut self) -> Result<()> {
        self.check_bindings()
    }
    fn draw_indirect(
        &mut self,
        args: Buffer,
        offset: u64,
        count: u32,
        indexed: bool,
    ) -> Result<()> {
        let stride = if indexed {
            DrawIndexedArgs::BYTES
        } else {
            DrawArgs::BYTES
        };
        self.check_args(args, offset, count as u64 * stride)?;
        let words = self.device.states.indirect.get(&args).cloned().flatten();
        let Some(words) = words else {
            self.check_draw(None, None)?;
            if indexed {
                self.check_indices(0)?
            }
            self.count(count, 0, 1);
            return Ok(());
        };
        let step = (stride / 4) as usize;
        for i in 0..count as usize {
            let w = &words[(offset / 4) as usize + i * step..][..step];
            let (elements, instances, first) = (w[0], w[1], w[2]);
            let first_instance = w[step - 1];
            if first_instance != 0 && !self.device.support.caps.indirect_first_instance {
                return Err(Error::unsupported(format!(
                    "indirect command {i} starts at instance {first_instance}"
                )));
            }
            let instances = first_instance..first_instance + instances;
            if indexed {
                self.check_draw(None, Some(&instances))?;
                self.check_indices(first + elements)?
            } else {
                self.check_draw(Some(&(first..first + elements)), Some(&instances))?
            }
            self.count(1, elements as u64, instances.len() as u64)
        }
        Ok(())
    }
}
