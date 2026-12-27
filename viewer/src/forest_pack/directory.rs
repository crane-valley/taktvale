//! TVFIR003 changes the directory only. Stored page bytes and offsets stay put.
use super::{
    FOOTER, Group, Index, MAX_FILE, Model, Pack, Page, Probe, Region, Surface,
    fields::{Reader, Writer, publish},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

pub(super) const MAGIC: &[u8; 8] = b"TVFIR003";

fn put_range(w: &mut Writer, r: &Region) -> Result<()> {
    w.word(r.start.try_into()?);
    w.word(r.length.try_into()?);
    w.digest(&r.digest)
}

fn region(r: &mut Reader<'_>) -> Result<Region> {
    Ok(Region {
        start: r.word()?.into(),
        length: r.word()?.into(),
        digest: r.digest()?,
    })
}

fn next_name<T>(r: &mut Reader<'_>, keys: &BTreeMap<String, T>) -> Result<String> {
    let key = r.name()?;
    ensure!(
        keys.last_key_value().is_none_or(|(prev, _)| prev < &key),
        "Unordered forest table"
    );
    Ok(key)
}

impl Index {
    pub(super) fn binary(&self, payload: u64) -> Result<Vec<u8>> {
        self.validate(payload, true)?;
        let mut w = Writer::default();
        w.byte(self.materials.len() as u8);
        w.byte(self.skies.len() as u8);
        w.byte(self.models.len() as u8);
        w.byte(0);
        let mut slots = BTreeMap::new();
        for (key, surface) in &self.materials {
            slots.insert(key, slots.len() as u8);
            w.name(key)?;
            w.word(surface.size);
            w.byte(u8::from(surface.cutout));
            put_range(&mut w, &surface.region)?;
        }
        for (key, sky) in &self.skies {
            w.name(key)?;
            for size in sky.size {
                w.word(size);
            }
            for band in sky.diffuse {
                w.floats(band);
            }
            w.floats(sky.sun);
            put_range(&mut w, &sky.region)?;
        }
        for (key, model) in &self.models {
            w.name(key)?;
            w.floats(model.min);
            w.floats(model.max);
            w.byte(model.levels.len() as u8);
            for page in &model.levels {
                put_range(&mut w, &page.region)?;
                w.byte(u8::from(page.decoded_digest.is_some()));
                if let Some(hash) = &page.decoded_digest {
                    w.digest(hash)?;
                }
                w.byte(page.groups.len() as u8);
                for group in &page.groups {
                    w.byte(slots[&group.material]);
                    w.word(group.vertices);
                    w.word(group.indices);
                }
            }
        }
        Ok(w.0)
    }

    pub(super) fn from_binary(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        let nm = r.count(1, 64)?;
        let ns = r.count(1, 4)?;
        let nd = r.count(1, 160)?;
        r.count(0, 0)?;
        let mut index = Index::default();
        for _ in 0..nm {
            let key = next_name(&mut r, &index.materials)?;
            index.materials.insert(
                key,
                Surface {
                    size: r.word()?,
                    cutout: r.count(0, 1)? != 0,
                    region: region(&mut r)?,
                },
            );
        }
        let materials: Vec<_> = index.materials.keys().collect();
        for _ in 0..ns {
            let key = next_name(&mut r, &index.skies)?;
            let size = [r.word()?, r.word()?];
            let mut diffuse = [[0.; 3]; 9];
            for d in &mut diffuse {
                *d = r.floats()?;
            }
            index.skies.insert(
                key,
                Probe {
                    size,
                    diffuse,
                    sun: r.floats()?,
                    region: region(&mut r)?,
                },
            );
        }
        for _ in 0..nd {
            let key = next_name(&mut r, &index.models)?;
            let min = r.floats()?;
            let max = r.floats()?;
            let n = r.count(1, 3)?;
            let mut levels = Vec::with_capacity(n.into());
            for _ in 0..n {
                let region = region(&mut r)?;
                let decoded_digest = if r.count(0, 1)? == 1 {
                    Some(r.digest()?)
                } else {
                    None
                };
                let ng = r.count(1, 16)?;
                let mut groups = Vec::with_capacity(ng.into());
                for _ in 0..ng {
                    let slot = r.count(0, nm - 1)?;
                    groups.push(Group {
                        material: materials[usize::from(slot)].clone(),
                        vertices: r.word()?,
                        indices: r.word()?,
                    });
                }
                levels.push(Page {
                    groups,
                    region,
                    decoded_digest,
                });
            }
            index.models.insert(key, Model { min, max, levels });
        }
        r.end()?;
        Ok(index)
    }
}

impl Pack {
    /// Offline conversion. Publish a new verified pack without recompressing any mesh.
    pub fn reindex(&self, target: &Path) -> Result<serde_json::Value> {
        self.publish_index(target, None)
    }

    /// Offline recook of one opaque surface, preserving all other payloads and offsets.
    pub fn replace_surface(
        mut self,
        name: &str,
        bytes: &[u8],
        target: &Path,
    ) -> Result<serde_json::Value> {
        let surface = self.index.materials.get(name).context("Missing surface")?;
        ensure!(
            !surface.cutout && surface.region.length == bytes.len() as u64,
            "Incompatible surface"
        );
        // The output verification covers every range except the discarded input.
        self.read(&surface.region)?;
        let start = surface.region.start;
        self.index.materials.get_mut(name).unwrap().region.digest =
            format!("{:x}", Sha256::digest(bytes));
        self.publish_index(target, Some((start, bytes)))
    }

    fn publish_index(
        &self,
        target: &Path,
        replacement: Option<(u64, &[u8])>,
    ) -> Result<serde_json::Value> {
        let index = self.index.binary(self.payload_bytes)?;
        let size = index.len() as u64;
        ensure!(
            size <= 1 << 20 && self.payload_bytes + size + FOOTER <= MAX_FILE,
            "Directory too large"
        );
        let digest = Sha256::digest(&index);
        publish(
            target,
            |file| {
                let mut reader = self
                    .file
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Pack reader failed"))?;
                reader.seek(SeekFrom::Start(0))?;
                let copied = std::io::copy(&mut (&mut *reader).take(self.payload_bytes), file)?;
                ensure!(copied == self.payload_bytes, "Short source pack");
                if let Some((start, bytes)) = replacement {
                    file.seek(SeekFrom::Start(start))?;
                    file.write_all(bytes)?;
                    file.seek(SeekFrom::Start(self.payload_bytes))?;
                }
                file.write_all(&index)?;
                file.write_all(&(size as u32).to_le_bytes())?;
                file.write_all(&digest)?;
                file.write_all(MAGIC)?;
                Ok(())
            },
            |path| {
                let cooked = Pack::open(path).context("Verify binary forest directory")?;
                ensure!(cooked.digest == format!("{digest:x}"), "Changed directory");
                cooked.verify()?;
                Ok(
                    serde_json::json!({"format":"TVFIR003","source":self.digest,"pack":cooked.digest,
                "payload_bytes":self.payload_bytes,"source_directory_bytes":self.bytes-self.payload_bytes-FOOTER,
                "directory_bytes":size,"bytes":cooked.bytes}),
                )
            },
        )
    }
}
