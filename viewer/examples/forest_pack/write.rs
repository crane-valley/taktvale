use crate::archive::{
    COMPRESSED_MAGIC, Group, Index, MAGIC, MAX_FILE, Model, Pack, Page, Probe, Region, Surface,
};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

struct Payloads {
    output: BufWriter<File>,
    size: u64,
}
impl Payloads {
    fn bytes(&mut self, data: &[u8]) -> Result<Region> {
        let start = self.size;
        let length = data.len() as u64;
        ensure!(start + length < MAX_FILE, "Library exceeds size budget");
        self.output.write_all(data)?;
        self.size += length;
        Ok(Region {
            start,
            length,
            digest: format!("{:x}", Sha256::digest(data)),
        })
    }
}

pub struct Writer {
    payloads: Payloads,
    encoder: Option<taktvale_mesh_codec::Encoder>,
    pub index: Index,
}
impl Writer {
    pub fn start(path: &Path) -> Result<Self> {
        Ok(Self {
            payloads: Payloads {
                output: BufWriter::new(File::create_new(path)?),
                size: 0,
            },
            encoder: None,
            index: Index::default(),
        })
    }
    pub fn compressed(path: &Path) -> Result<Self> {
        let encoder = taktvale_mesh_codec::Encoder::new()?;
        let mut writer = Self::start(path)?;
        writer.encoder = Some(encoder);
        Ok(writer)
    }
    pub fn texture(&mut self, key: &str, size: u32, cutout: bool, data: &[u8]) -> Result<()> {
        let region = self.payloads.bytes(data)?;
        let layer = Surface {
            size,
            cutout,
            region,
        };
        ensure!(
            self.index
                .materials
                .insert(key.to_string(), layer)
                .is_none(),
            "Duplicate material {key}"
        );
        Ok(())
    }
    pub fn sky(
        &mut self,
        key: &str,
        diffuse: [[f32; 3]; 9],
        sun: [f32; 3],
        data: &[u8],
    ) -> Result<()> {
        let region = self.payloads.bytes(data)?;
        self.index.skies.insert(
            key.to_string(),
            Probe {
                size: [2048, 1024],
                diffuse,
                sun,
                region,
            },
        );
        Ok(())
    }
    fn mesh_bytes(&mut self, groups: &[Group], data: &[u8]) -> Result<(Region, Option<String>)> {
        let encoded = match &mut self.encoder {
            Some(encoder) => {
                encoder.encode(data, groups.iter().map(|g| (g.vertices, g.indices)))?
            }
            None => None,
        };
        let decoded_digest = encoded
            .as_ref()
            .map(|_| format!("{:x}", Sha256::digest(data)));
        let region = self.payloads.bytes(encoded.unwrap_or(data))?;
        Ok((region, decoded_digest))
    }
    pub fn mesh(
        &mut self,
        name: &str,
        bounds: [[f32; 3]; 2],
        groups: Vec<Group>,
        data: &[u8],
    ) -> Result<()> {
        let (region, decoded_digest) = self.mesh_bytes(&groups, data)?;
        self.index
            .models
            .entry(name.to_string())
            .or_insert_with(|| Model {
                min: bounds[0],
                max: bounds[1],
                levels: vec![],
            })
            .levels
            .push(Page {
                region,
                groups,
                decoded_digest,
            });
        Ok(())
    }
    pub fn finish(mut self, path: &Path) -> Result<Pack> {
        let index = serde_json::to_vec(&self.index)?;
        let output = &mut self.payloads.output;
        output.write_all(&index)?;
        output.write_all(&(index.len() as u32).to_le_bytes())?;
        output.write_all(&Sha256::digest(&index))?;
        output.write_all(if self.encoder.is_some() {
            COMPRESSED_MAGIC
        } else {
            MAGIC
        })?;
        output.flush()?;
        drop(self);
        let pack = Pack::open(path)?;
        pack.verify()?;
        Ok(pack)
    }
}

/// Repack a verified range at a time. The old and new packs never share
/// a writable file, even when two names point to the same input.
pub fn compress(input: &Path, output: &Path) -> Result<serde_json::Value> {
    enum Payload<'a> {
        Raw(&'a mut Region),
        Mesh(&'a mut Page),
    }
    let mut source = Pack::open(input)?;
    let mut writer = Writer::compressed(output)?;
    let mut index = std::mem::take(&mut source.index);
    // Materials and levels can be interleaved. Preserve physical order
    // as well as logical level order, including when repacking version 2.
    let mut items = Vec::new();
    for sky in index.skies.values_mut() {
        items.push((sky.region.start, Payload::Raw(&mut sky.region)));
    }
    for surface in index.materials.values_mut() {
        items.push((surface.region.start, Payload::Raw(&mut surface.region)));
    }
    for model in index.models.values_mut() {
        for page in &mut model.levels {
            items.push((page.region.start, Payload::Mesh(page)));
        }
    }
    items.sort_unstable_by_key(|item| item.0);
    let mut geometry = Vec::new();
    let mut stored = 0;
    let mut decoded = 0;
    let mut compressed = 0;
    let mut pages = 0;
    for (_, item) in items {
        match item {
            Payload::Raw(region) => *region = writer.payloads.bytes(&source.read(region)?)?,
            Payload::Mesh(page) => {
                geometry = source.geometry_into(page, geometry)?;
                let (region, digest) = writer.mesh_bytes(&page.groups, &geometry)?;
                ensure!(
                    page.decoded_digest() == digest.as_deref().unwrap_or(&region.digest),
                    "Changed mesh bytes"
                );
                page.region = region;
                page.decoded_digest = digest;
                decoded += page.decoded_bytes();
                stored += page.region.length;
                pages += 1;
                compressed += usize::from(page.decoded_digest.is_some());
            }
        }
    }
    writer.index = index;
    let packed = writer.finish(output)?;
    Ok(
        serde_json::json!({"format":"TVFIR002","source":source.digest,"pack":packed.digest,
        "bytes":packed.bytes,"pages":pages,"compressed_pages":compressed,
        "stored_mesh_bytes":stored,"decoded_mesh_bytes":decoded}),
    )
}
