use crate::archive::{Group, Index, MAGIC, MAX_FILE, Model, Pack, Page, Probe, Region, Surface};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

pub struct Writer {
    output: BufWriter<File>,
    size: u64,
    pub index: Index,
}
impl Writer {
    pub fn start(path: &Path) -> Result<Self> {
        Ok(Self {
            output: BufWriter::new(File::create_new(path)?),
            size: 0,
            index: Index::default(),
        })
    }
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
    pub fn texture(&mut self, key: &str, size: u32, cutout: bool, data: &[u8]) -> Result<()> {
        let region = self.bytes(data)?;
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
        let region = self.bytes(data)?;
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
    pub fn mesh(
        &mut self,
        name: &str,
        bounds: [[f32; 3]; 2],
        groups: Vec<Group>,
        data: &[u8],
    ) -> Result<()> {
        let region = self.bytes(data)?;
        self.index
            .models
            .entry(name.to_string())
            .or_insert_with(|| Model {
                min: bounds[0],
                max: bounds[1],
                levels: vec![],
            })
            .levels
            .push(Page { region, groups });
        Ok(())
    }
    pub fn finish(mut self, path: &Path) -> Result<Pack> {
        let index = serde_json::to_vec(&self.index)?;
        self.output.write_all(&index)?;
        self.output.write_all(&(index.len() as u32).to_le_bytes())?;
        self.output.write_all(&Sha256::digest(&index))?;
        self.output.write_all(MAGIC)?;
        self.output.flush()?;
        drop(self);
        let pack = Pack::open(path)?;
        pack.verify()?;
        Ok(pack)
    }
}
