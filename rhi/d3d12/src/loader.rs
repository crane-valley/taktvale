use super::{
    Shared,
    format::formats,
    memory::{Chunk, Core, lock, write_rows},
    record::{footprint, subresource},
};
use std::{collections::VecDeque, sync::Arc};
use taktvale_gpu::*;
use windows::Win32::{Foundation::HANDLE, Graphics::Direct3D12::*};

const CHUNK: u64 = 32 << 20;
const CHUNKS: usize = 3;

pub struct NewImage {
    pub resource: Shared<ID3D12Resource>,
    pub desc: TextureDesc<'static>,
    pub after: Access,
    written: Vec<u64>,
}
impl NewImage {
    pub fn filled(&self) -> impl Iterator<Item = u32> {
        (0..).zip(&self.written).filter(|w| *w.1 > 0).map(|w| w.0)
    }
}
pub struct NewBlock {
    pub resource: Shared<ID3D12Resource>,
    pub size: u64,
}

/// What a loader made. Its copies may still run.
pub struct Batch {
    pub(super) core: Arc<Core>,
    pub(super) value: u64,
    pub(super) buffers: Vec<NewBlock>,
    pub(super) textures: Vec<NewImage>,
}
impl Batch {
    fn resources(&mut self) -> Vec<Shared<ID3D12Resource>> {
        let buffers = self.buffers.drain(..).map(|b| b.resource);
        buffers
            .chain(self.textures.drain(..).map(|t| t.resource))
            .collect()
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        let left = self.resources();
        if !left.is_empty() {
            lock(&self.core.dropped).push((self.value, left))
        }
    }
}

pub struct Sheet {
    chunk: Chunk,
    list: Shared<ID3D12GraphicsCommandList4>,
    allocator: Shared<ID3D12CommandAllocator>,
    pub value: u64,
    open: bool,
}

pub struct Loader {
    core: Arc<Core>,
    sheets: VecDeque<Sheet>,
    batch: Batch,
}

impl Loader {
    pub(super) fn new(core: Arc<Core>) -> Self {
        let batch = Batch {
            core: core.clone(),
            value: 0,
            buffers: vec![],
            textures: vec![],
        };
        Self {
            core,
            sheets: VecDeque::new(),
            batch,
        }
    }
    fn close(&mut self) -> Result<()> {
        if let Some(s) = self.sheets.back_mut().filter(|s| s.open) {
            // SAFETY: Only this loader records into the list.
            unsafe { s.list.0.Close() }.map_err(|e| self.core.fault("loader", e))?;
            s.value = self.core.signal_copies(&s.list.0)?;
            s.open = false;
            self.batch.value = s.value
        }
        Ok(())
    }
    fn spare(&mut self) -> Option<Sheet> {
        let mut kept = lock(&self.core.sheets);
        let closed = kept.iter().chain(self.sheets.front());
        let first = closed.map(|s| s.value).min()?;
        let full = self.sheets.len() + kept.len() >= CHUNKS;
        if first > self.core.copies_done() && !full {
            return None;
        }
        match kept.iter().position(|s| s.value == first) {
            Some(i) => Some(kept.swap_remove(i)),
            None => self.sheets.pop_front(),
        }
    }
    fn room(&mut self, size: u64, align: u64) -> Result<u64> {
        if let Some(s) = self.sheets.back_mut().filter(|s| s.open)
            && let Some(at) = s.chunk.take(size, align)
        {
            return Ok(at);
        }
        self.close()?;
        let sheet = match self.spare() {
            Some(mut s) => {
                // SAFETY: Without an event the call returns when the value is
                // reached. The list and its memory are idle from then on.
                unsafe {
                    self.core
                        .copied
                        .0
                        .SetEventOnCompletion(s.value, HANDLE::default())
                        .and_then(|()| s.allocator.0.Reset())
                        .and_then(|()| s.list.0.Reset(&s.allocator.0, None::<&ID3D12PipelineState>))
                }
                .map_err(|e| self.core.fault("loader", e))?;
                s.chunk.reset();
                s.open = true;
                s
            }
            None => {
                let kind = D3D12_COMMAND_LIST_TYPE_COPY;
                self.core.count();
                self.core.count();
                // SAFETY: Creates objects that this loader owns.
                let (allocator, list) = unsafe {
                    let device = &self.core.device.0;
                    let allocator: ID3D12CommandAllocator = device
                        .CreateCommandAllocator(kind)
                        .map_err(|e| self.core.fault("loader", e))?;
                    let none = None::<&ID3D12PipelineState>;
                    let list = device.CreateCommandList(0, kind, &allocator, none);
                    (allocator, list.map_err(|e| self.core.fault("loader", e))?)
                };
                Sheet {
                    chunk: Chunk::new(&self.core, CHUNK)?,
                    list: Shared(list),
                    allocator: Shared(allocator),
                    value: 0,
                    open: true,
                }
            }
        };
        self.sheets.push_back(sheet);
        let s = self.sheets.back_mut().unwrap();
        s.chunk
            .take(size, align)
            .ok_or_else(|| Error::OutOfMemory("staging".into()))
    }
}

impl taktvale_gpu::Loader for Loader {
    type Loaded = Batch;

    fn create_buffer(&mut self, desc: &BufferDesc, _: Access) -> Result<NewBuffer> {
        let resource = Shared(self.core.device_buffer(desc)?);
        self.batch.buffers.push(NewBlock {
            resource,
            size: desc.size,
        });
        Ok(NewBuffer(self.batch.buffers.len() - 1))
    }
    fn create_texture(&mut self, desc: &TextureDesc, after: Access) -> Result<NewTexture> {
        desc.check_loaded(&self.core.support)?;
        let resource = Shared(self.core.texture(desc, true)?);
        self.batch.textures.push(NewImage {
            resource,
            desc: nameless(desc),
            after,
            written: vec![0; desc.mips as usize],
        });
        Ok(NewTexture(self.batch.textures.len() - 1))
    }
    fn write_buffer(&mut self, to: NewBuffer, offset: u64, bytes: &[u8]) -> Result<()> {
        let mut done = 0;
        for part in bytes.chunks(CHUNK as usize) {
            let at = self.room(part.len() as u64, 16)?;
            let sheet = self.sheets.back().unwrap();
            sheet.chunk.write(at, part);
            let target = self
                .batch
                .buffers
                .get(to.0)
                .ok_or_else(|| Error::Stale("new buffer".into()))?;
            if offset + done + part.len() as u64 > target.size {
                return Err(Error::invalid("a write past the end of a buffer"));
            }
            // SAFETY: Both ranges are inside of their buffers.
            unsafe {
                let from = &sheet.chunk.resource.0;
                sheet.list.0.CopyBufferRegion(
                    &target.resource.0,
                    offset + done,
                    from,
                    at,
                    part.len() as u64,
                )
            }
            done += part.len() as u64
        }
        Ok(())
    }
    fn write_texture(
        &mut self,
        to: NewPart,
        size: [u32; 2],
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<()> {
        let image = self.batch.textures.get(to.texture.0);
        let (desc, resource) = image
            .map(|i| (i.desc, i.resource.clone()))
            .ok_or_else(|| Error::Stale("new texture".into()))?;
        let row = desc.format.row_bytes(size[0]);
        let rows = desc.format.rows(size[1]);
        if row_bytes < row
            || (bytes.len() as u64) < (rows as u64 - 1) * row_bytes as u64 + row as u64
        {
            return Err(Error::invalid("fewer bytes than texels"));
        }
        let pitch = row.next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let block = desc.format.block()[1];
        let most = (CHUNK / pitch as u64) as u32;
        let mut first = 0;
        while first < rows {
            let count = most.min(rows - first);
            let at = self.room(
                pitch as u64 * count as u64,
                D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64,
            )?;
            let sheet = self.sheets.back().unwrap();
            let part = &bytes[first as usize * row_bytes as usize..];
            let part = &part[..part.len().min(count as usize * row_bytes as usize)];
            write_rows(&sheet.chunk, at, pitch, row, row_bytes, part);
            let height = (count * block).min(size[1] - first * block);
            let from = footprint(&sheet.chunk.resource.0, at, pitch, [size[0], height], &desc)?;
            let (index, z) = subresource(&desc, to.mip, to.layer);
            let target = super::record::place(&resource.0, index);
            // SAFETY: The rows were written above, and the part is inside of the
            // mip or the runtime refuses the list.
            unsafe {
                let y = to.origin[1] + first * block;
                sheet
                    .list
                    .0
                    .CopyTextureRegion(&target, to.origin[0], y, z, &from, None)
            }
            first += count
        }
        let image = &mut self.batch.textures[to.texture.0];
        image.written[to.mip as usize] += size[0] as u64 * size[1] as u64;
        Ok(())
    }
    fn finish(&mut self) -> Result<Batch> {
        self.close()?;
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
        let next = Batch {
            core: self.core.clone(),
            value: self.batch.value,
            buffers: vec![],
            textures: vec![],
        };
        Ok(std::mem::replace(&mut self.batch, next))
    }
}
impl Drop for Loader {
    fn drop(&mut self) {
        lock(&self.core.sheets).extend(self.sheets.drain(..).filter(|s| !s.open));
        self.core.trim()
    }
}

pub fn nameless(d: &TextureDesc) -> TextureDesc<'static> {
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
pub fn planes(desc: &TextureDesc) -> u32 {
    formats(desc.format).map_or(1, |f| f.planes)
}
