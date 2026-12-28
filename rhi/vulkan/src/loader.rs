use crate::{
    barrier::{self, Move, Part, range},
    device::nameless,
    format::aspect,
    gpu::{CommandPool, Gpu, Ticket, fault, lock},
    memory::{Image, Room, Side},
};
use ash::vk;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use taktvale_gpu::*;

const CHUNK: u64 = 32 << 20;
const CHUNKS: usize = 3;

pub struct NewImage {
    pub image: Image,
    pub desc: TextureDesc<'static>,
    pub after: Access,
    written: Vec<u64>,
}
impl NewImage {
    fn filled(&self) -> impl Iterator<Item = u32> {
        (0..).zip(&self.written).filter(|w| *w.1 > 0).map(|w| w.0)
    }
}
pub struct NewBlock {
    pub room: Room,
    pub after: Access,
    written: bool,
}

pub struct Batch {
    bin: Arc<Bin>,
    pub(crate) copied: Option<Copied>,
    pub(crate) buffers: Vec<NewBlock>,
    pub(crate) textures: Vec<NewImage>,
}

pub struct Copied {
    pub gpu: Arc<Gpu>,
    pub ticket: Arc<Ticket>,
    pub semaphore: vk::Semaphore,
}

#[derive(Default)]
pub struct Handover {
    pub images: Vec<(Move, vk::Image, vk::ImageSubresourceRange)>,
    pub buffers: Vec<(Move, vk::Buffer)>,
}

impl Batch {
    pub(crate) fn comes_from(&self, bin: &Arc<Bin>) -> bool {
        Arc::ptr_eq(&self.bin, bin)
    }
    pub(crate) fn handover(&self, from: u32, to: u32) -> Handover {
        let mut out = Handover::default();
        for b in self.buffers.iter().filter(|b| b.written) {
            let m = Move {
                from,
                to,
                after: b.after,
                depth: false,
            };
            out.buffers.push((m, b.room.raw))
        }
        for t in &self.textures {
            let m = Move {
                from,
                to,
                after: t.after,
                depth: t.desc.format.is_depth(),
            };
            let whole = t.filled().count() == t.desc.mips as usize;
            let parts = if whole {
                vec![(0, t.desc.mips)]
            } else {
                t.filled().map(|mip| (mip, 1)).collect()
            };
            for mips in parts {
                let part = Part {
                    mips,
                    layers: (0, t.desc.layers),
                };
                out.images
                    .push((m, t.image.raw, range(t.desc.format, part)))
            }
        }
        out
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        if let Some(copied) = self.copied.take() {
            let dropped = Dropped {
                copied,
                _buffers: std::mem::take(&mut self.buffers),
                _textures: std::mem::take(&mut self.textures),
            };
            lock(&self.bin.0).push(dropped)
        }
    }
}

struct Dropped {
    copied: Copied,
    _buffers: Vec<NewBlock>,
    _textures: Vec<NewImage>,
}
#[derive(Default)]
pub struct Bin(Mutex<Vec<Dropped>>);
impl Bin {
    pub fn empty(&self) {
        let done = |d: &mut Dropped| d.copied.ticket.done().unwrap_or(true);
        for d in lock(&self.0).extract_if(.., done) {
            d.end()
        }
    }
}
impl Dropped {
    fn end(self) {
        // SAFETY: The submission that signals it is done, and nobody waits for it.
        unsafe {
            let device = &self.copied.gpu.device;
            device.destroy_semaphore(self.copied.semaphore, None)
        }
    }
}
impl Drop for Bin {
    fn drop(&mut self) {
        for d in lock(&self.0).drain(..) {
            let _ = d.copied.ticket.wait();
            d.end()
        }
    }
}

struct Sheet {
    room: Room,
    used: u64,
    pool: CommandPool,
    list: vk::CommandBuffer,
    ticket: Option<Arc<Ticket>>,
    open: bool,
}
impl Sheet {
    fn new(gpu: &Arc<Gpu>) -> Result<Self> {
        let (pool, list) = commands(gpu, gpu.copies.family, "loader")?;
        let usage = vk::BufferUsageFlags::TRANSFER_SRC;
        Ok(Self {
            room: Room::new(gpu, "staging", CHUNK, usage, Side::Upload)?,
            used: 0,
            pool,
            list,
            ticket: None,
            open: false,
        })
    }
    fn begin(&mut self, gpu: &Gpu) -> Result<()> {
        begin(gpu, &self.pool, self.list)?;
        (self.used, self.open, self.ticket) = (0, true, None);
        Ok(())
    }
    fn take(&mut self, size: u64) -> Option<u64> {
        let at = self.used.next_multiple_of(16);
        (at + size <= CHUNK).then(|| {
            self.used = at + size;
            at
        })
    }
}

pub fn commands(
    gpu: &Arc<Gpu>,
    family: u32,
    name: &str,
) -> Result<(CommandPool, vk::CommandBuffer)> {
    let info = vk::CommandPoolCreateInfo::default()
        .flags(vk::CommandPoolCreateFlags::TRANSIENT)
        .queue_family_index(family);
    // SAFETY: The structures outlive the calls. The list goes with its pool.
    unsafe {
        let made = gpu.device.create_command_pool(&info, None);
        let pool = CommandPool::new(gpu, name, made)?;
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool.raw)
            .command_buffer_count(1);
        gpu.count();
        let list = gpu
            .device
            .allocate_command_buffers(&info)
            .map_err(|e| fault(name, e))?[0];
        Ok((pool, list))
    }
}
pub fn begin(gpu: &Gpu, pool: &CommandPool, list: vk::CommandBuffer) -> Result<()> {
    let info =
        vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    // SAFETY: The caller waited for the last submission of the list, and nobody
    // else records from this pool.
    unsafe {
        gpu.device
            .reset_command_pool(pool.raw, Default::default())
            .and_then(|()| gpu.device.begin_command_buffer(list, &info))
    }
    .map_err(|e| fault("command list", e))
}

pub struct Loader {
    gpu: Arc<Gpu>,
    sheets: VecDeque<Sheet>,
    batch: Batch,
}

impl Loader {
    pub(crate) fn new(gpu: Arc<Gpu>, bin: Arc<Bin>) -> Self {
        Self {
            gpu,
            sheets: VecDeque::new(),
            batch: Batch {
                bin,
                copied: None,
                buffers: vec![],
                textures: vec![],
            },
        }
    }
    fn close(&mut self, signal: &[vk::Semaphore]) -> Result<()> {
        let Some(s) = self.sheets.back_mut().filter(|s| s.open) else {
            return Ok(());
        };
        s.open = false;
        let lists = [s.list];
        let info = vk::SubmitInfo::default()
            .command_buffers(&lists)
            .signal_semaphores(signal);
        // SAFETY: Only this loader records into the list.
        unsafe { self.gpu.device.end_command_buffer(s.list) }.map_err(|e| fault("loader", e))?;
        s.ticket = Some(self.gpu.submit(&self.gpu.copies, info)?);
        Ok(())
    }
    fn room(&mut self, size: u64) -> Result<(&Sheet, u64)> {
        let open = self.sheets.back_mut().filter(|s| s.open);
        let mut at = open.and_then(|s| s.take(size));
        if at.is_none() {
            self.close(&[])?;
            let idle = |s: &Sheet| s.ticket.as_ref().map_or(Ok(true), |t| t.done());
            let next = match self.sheets.front() {
                Some(s) if self.sheets.len() >= CHUNKS || idle(s)? => {
                    let s = self.sheets.pop_front().unwrap();
                    if let Some(t) = &s.ticket {
                        t.wait()?
                    }
                    s
                }
                _ => Sheet::new(&self.gpu)?,
            };
            self.sheets.push_back(next);
            let s = self.sheets.back_mut().unwrap();
            s.begin(&self.gpu)?;
            at = s.take(size)
        }
        let at = at.ok_or_else(|| Error::OutOfMemory("staging".into()))?;
        Ok((self.sheets.back().unwrap(), at))
    }
}

impl taktvale_gpu::Loader for Loader {
    type Loaded = Batch;

    fn create_buffer(&mut self, desc: &BufferDesc, after: Access) -> Result<NewBuffer> {
        self.batch.buffers.push(NewBlock {
            room: Room::of(&self.gpu, desc, true)?,
            after,
            written: false,
        });
        Ok(NewBuffer(self.batch.buffers.len() - 1))
    }
    fn create_texture(&mut self, desc: &TextureDesc, after: Access) -> Result<NewTexture> {
        desc.check_loaded(&self.gpu.known.support)?;
        self.batch.textures.push(NewImage {
            image: Image::new(&self.gpu, desc, vk::ImageUsageFlags::TRANSFER_DST)?,
            desc: nameless(desc),
            after,
            written: vec![0; desc.mips as usize],
        });
        Ok(NewTexture(self.batch.textures.len() - 1))
    }
    fn write_buffer(&mut self, to: NewBuffer, offset: u64, bytes: &[u8]) -> Result<()> {
        let missing = || Error::Stale("new buffer".into());
        let target = self.batch.buffers.get(to.0).ok_or_else(missing)?;
        if offset + bytes.len() as u64 > target.room.size {
            return Err(Error::invalid("a write past the end of a buffer"));
        }
        let raw = target.room.raw;
        let mut done = 0;
        for part in bytes.chunks(CHUNK as usize) {
            let size = part.len() as u64;
            let device = self.gpu.device.clone();
            let (sheet, at) = self.room(size)?;
            sheet.room.write(at, part);
            let copy = [vk::BufferCopy {
                src_offset: at,
                dst_offset: offset + done,
                size,
            }];
            // SAFETY: Both ranges are inside of their buffers.
            unsafe { device.cmd_copy_buffer(sheet.list, sheet.room.raw, raw, &copy) }
            done += size
        }
        self.batch.buffers[to.0].written = true;
        Ok(())
    }
    fn write_texture(
        &mut self,
        to: NewPart,
        size: [u32; 2],
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<()> {
        let missing = || Error::Stale("new texture".into());
        let image = self.batch.textures.get(to.texture.0).ok_or_else(missing)?;
        let (desc, raw) = (image.desc, image.image.raw);
        let row = desc.format.row_bytes(size[0]);
        let rows = desc.format.rows(size[1]);
        if row_bytes < row
            || (bytes.len() as u64) < (rows as u64 - 1) * row_bytes as u64 + row as u64
        {
            return Err(Error::invalid("fewer bytes than texels"));
        }
        let mut blank = image.written[to.mip as usize] == 0;
        let block = desc.format.block()[1];
        let most = (CHUNK / row as u64) as u32;
        let mut first = 0;
        while first < rows {
            let count = most.min(rows - first);
            let gpu = self.gpu.clone();
            let (sheet, at) = self.room(row as u64 * count as u64)?;
            if std::mem::take(&mut blank) {
                let mut batch = barrier::Batch::default();
                let part = Part {
                    mips: (to.mip, 1),
                    layers: (0, desc.layers),
                };
                batch.fill(raw, desc.format, part);
                batch.record(&gpu, sheet.list)
            }
            let part = &bytes[first as usize * row_bytes as usize..];
            let part = &part[..part.len().min(count as usize * row_bytes as usize)];
            sheet.room.write_rows(at, row, row_bytes, part);
            let origin = [to.origin[0], to.origin[1] + first * block];
            let height = (count * block).min(size[1] - first * block);
            let copy = [image_copy(
                &desc,
                (to.mip, to.layer),
                origin,
                [size[0], height],
                (at, 0),
            )];
            let layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
            // SAFETY: The rows were written above, and the mip is in the layout.
            unsafe {
                let from = sheet.room.raw;
                gpu.device
                    .cmd_copy_buffer_to_image(sheet.list, from, raw, layout, &copy)
            }
            first += count
        }
        let image = &mut self.batch.textures[to.texture.0];
        image.written[to.mip as usize] += size[0] as u64 * size[1] as u64;
        Ok(())
    }
    fn finish(&mut self) -> Result<Batch> {
        for t in &self.batch.textures {
            for (mip, texels) in (0..).zip(&t.written) {
                let [w, h] = t.desc.mip_size(mip);
                let whole = w as u64 * h as u64 * t.desc.slices(mip) as u64;
                if *texels != whole && (*texels > 0 || mip == 0) {
                    return Err(Error::invalid(format!(
                        "mip {mip} has {texels} of {whole} texels"
                    )));
                }
            }
        }
        let gpu = self.gpu.clone();
        let handover = self.batch.handover(gpu.copies.family, gpu.draws.family);
        if !handover.images.is_empty() || !handover.buffers.is_empty() {
            let mut batch = barrier::Batch::default();
            for (m, image, range) in &handover.images {
                batch.release_image(m, *image, *range)
            }
            for (m, buffer) in &handover.buffers {
                batch.release_buffer(m, *buffer)
            }
            let list = self.room(0)?.0.list;
            batch.record(&gpu, list);
            let semaphore = gpu.semaphore()?;
            if let Err(e) = self.close(&[semaphore]) {
                gpu.give_semaphore(semaphore);
                return Err(e);
            }
            let ticket = self.sheets.back().and_then(|s| s.ticket.clone());
            self.batch.copied = ticket.map(|ticket| Copied {
                gpu,
                ticket,
                semaphore,
            })
        }
        let next = Batch {
            bin: self.batch.bin.clone(),
            copied: None,
            buffers: vec![],
            textures: vec![],
        };
        Ok(std::mem::replace(&mut self.batch, next))
    }
}
impl Drop for Loader {
    fn drop(&mut self) {
        for t in self.sheets.iter().filter_map(|s| s.ticket.as_ref()) {
            let _ = t.wait();
        }
    }
}

pub fn image_copy(
    desc: &TextureDesc,
    (mip, layer): (u32, u32),
    origin: [u32; 2],
    size: [u32; 2],
    (offset, row): (u64, u32),
) -> vk::BufferImageCopy {
    let (part, z) = slice(desc, mip, layer);
    vk::BufferImageCopy {
        buffer_offset: offset,
        buffer_row_length: row,
        buffer_image_height: 0,
        image_subresource: part,
        image_offset: at(origin, z),
        image_extent: extent(size),
    }
}
/// The layer of a volume is a place along its depth.
pub fn slice(desc: &TextureDesc, mip: u32, layer: u32) -> (vk::ImageSubresourceLayers, u32) {
    let volume = matches!(desc.shape, Shape::Volume { .. });
    let part = vk::ImageSubresourceLayers {
        aspect_mask: aspect(desc.format),
        mip_level: mip,
        base_array_layer: if volume { 0 } else { layer },
        layer_count: 1,
    };
    (part, if volume { layer } else { 0 })
}
pub fn at(origin: [u32; 2], z: u32) -> vk::Offset3D {
    vk::Offset3D {
        x: origin[0] as i32,
        y: origin[1] as i32,
        z: z as i32,
    }
}
pub fn extent(size: [u32; 2]) -> vk::Extent3D {
    vk::Extent3D {
        width: size[0],
        height: size[1],
        depth: 1,
    }
}
