use crate::state::*;
use std::sync::{Arc, OnceLock};
use taktvale_gpu::*;

pub struct NullLoader {
    pub(crate) device: DeviceId,
    pub(crate) support: Support,
    pub(crate) lost: Arc<OnceLock<String>>,
    pub(crate) batch: Batch,
}

#[derive(Debug)]
pub(crate) struct NewBufferObject {
    pub object: BufferObject,
    pub after: Access,
    pub words: Option<Vec<u32>>,
    written: bool,
}

#[derive(Debug)]
pub(crate) struct NewTextureObject {
    pub object: TextureObject,
    pub after: Access,
    missing: Vec<u64>,
}

impl NewTextureObject {
    fn whole(&self, mip: u32) -> u64 {
        let desc = self.object.desc();
        desc.format.bytes(desc.mip_size(mip)) * desc.slices(mip) as u64
    }
    fn is_partial(&self) -> bool {
        let open = |(mip, &missing): (usize, &u64)| missing > 0 && missing < self.whole(mip as u32);
        self.missing.iter().enumerate().any(open)
    }
    pub fn blank(&self) -> Vec<u32> {
        let mips = 0..self.missing.len() as u32;
        mips.filter(|&m| self.missing[m as usize] > 0).collect()
    }
}

#[derive(Default, Debug)]
pub(crate) struct Batch {
    pub buffers: Vec<NewBufferObject>,
    pub textures: Vec<NewTextureObject>,
}

#[derive(Debug)]
pub struct NullLoaded {
    pub(crate) device: DeviceId,
    pub(crate) batch: Batch,
}

pub(crate) fn alive(lost: &OnceLock<String>) -> Result<()> {
    match lost.get() {
        Some(why) => Err(Error::Lost(why.clone())),
        None => Ok(()),
    }
}

fn write_words(words: &mut Option<Vec<u32>>, offset: u64, bytes: &[u8]) {
    if let Some(words) = words {
        for (i, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
            words[offset as usize / 4 + i] = u32::from_le_bytes(*word)
        }
    }
}

pub(crate) fn check_buffer(desc: &BufferDesc) -> Result<()> {
    if desc.size == 0 || desc.uses.is_empty() {
        return Err(Error::invalid(format!(
            "{}: a buffer needs bytes and a use",
            desc.name
        )));
    }
    Ok(())
}

pub(crate) fn blank_words(desc: &BufferDesc) -> Option<Vec<u32>> {
    desc.uses
        .contains(BufferUse::INDIRECT)
        .then(|| vec![0; desc.size.div_ceil(4) as usize])
}

impl Loader for NullLoader {
    type Loaded = NullLoaded;

    fn create_buffer(&mut self, desc: &BufferDesc, after: Access) -> Result<NewBuffer> {
        alive(&self.lost)?;
        check_buffer(desc)?;
        crate::check::check_buffer_uses(desc.name, after, desc.uses)?;
        self.batch.buffers.push(NewBufferObject {
            object: BufferObject {
                name: desc.name.to_owned(),
                size: desc.size,
                uses: desc.uses,
            },
            after,
            words: blank_words(desc),
            written: false,
        });
        Ok(NewBuffer(self.batch.buffers.len() - 1))
    }
    fn create_texture(&mut self, desc: &TextureDesc, after: Access) -> Result<NewTexture> {
        alive(&self.lost)?;
        desc.check_loaded(&self.support)?;
        crate::check::check_texture_uses(desc.name, after, desc.uses)?;
        let missing = (0..desc.mips)
            .map(|m| desc.format.bytes(desc.mip_size(m)) * desc.slices(m) as u64)
            .collect();
        self.batch.textures.push(NewTextureObject {
            object: TextureObject::new(desc),
            after,
            missing,
        });
        Ok(NewTexture(self.batch.textures.len() - 1))
    }
    fn write_buffer(&mut self, to: NewBuffer, offset: u64, bytes: &[u8]) -> Result<()> {
        alive(&self.lost)?;
        let b = self
            .batch
            .buffers
            .get_mut(to.0)
            .ok_or_else(|| Error::Stale(format!("{to:?}")))?;
        if !offset.is_multiple_of(4)
            || !bytes.len().is_multiple_of(4)
            || offset + bytes.len() as u64 > b.object.size
        {
            return Err(Error::invalid(format!(
                "{}: {} bytes at {offset}",
                b.object.name,
                bytes.len()
            )));
        }
        write_words(&mut b.words, offset, bytes);
        b.written = true;
        Ok(())
    }
    fn write_texture(
        &mut self,
        to: NewPart,
        size: [u32; 2],
        row_bytes: u32,
        bytes: &[u8],
    ) -> Result<()> {
        alive(&self.lost)?;
        let t = self
            .batch
            .textures
            .get_mut(to.texture.0)
            .ok_or_else(|| Error::Stale(format!("{to:?}")))?;
        let (rows, row) = t.object.region(to.mip, to.layer, to.origin, size)?;
        check_rows(rows, row, row_bytes, bytes.len())?;
        let missing = &mut t.missing[to.mip as usize];
        *missing = missing.saturating_sub(rows as u64 * row as u64);
        Ok(())
    }
    fn finish(&mut self) -> Result<NullLoaded> {
        alive(&self.lost)?;
        let empty = self
            .batch
            .buffers
            .iter()
            .find(|b| !b.written)
            .map(|b| &b.object.name);
        let open = self
            .batch
            .textures
            .iter()
            .find(|t| t.is_partial() || t.missing[0] > 0)
            .map(|t| &t.object.name);
        if let Some(name) = empty.or(open) {
            return Err(Error::invalid(format!("{name} was not filled")));
        }
        Ok(NullLoaded {
            device: self.device,
            batch: std::mem::take(&mut self.batch),
        })
    }
}

pub(crate) fn check_rows(rows: u32, row: u32, row_bytes: u32, given: usize) -> Result<()> {
    let need = row_bytes as u64 * (rows as u64 - 1) + row as u64;
    if row_bytes < row || (given as u64) < need {
        return Err(Error::invalid(format!(
            "{need} bytes in {rows} rows of {row} needed, {given} given"
        )));
    }
    Ok(())
}

pub(crate) fn note_words(words: &mut Option<Vec<u32>>, offset: u64, bytes: &[u8]) {
    write_words(words, offset, bytes)
}
