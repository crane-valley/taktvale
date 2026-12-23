//! A seekable file of material mip chains, sky probes and independent mesh levels.
//! Each byte range has its own digest so a loader need not read unseen geometry.
#[path = "forest_pack/directory.rs"]
mod directory;
#[path = "forest_pack/fields.rs"]
pub mod fields;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub const MAGIC: &[u8; 8] = b"TVFIR001";
pub const COMPRESSED_MAGIC: &[u8; 8] = b"TVFIR002";
pub const STRIDE: usize = taktvale_mesh_codec::STRIDE;
pub const MAX_FILE: u64 = 768 << 20;
/// Model-space grid widths of the two clustered forest detail levels.
pub fn cluster_cells(family: &str) -> Option<[f32; 2]> {
    let spacing = match family {
        "root" => 0.012,
        "twig" => 0.007,
        "stump" => 0.016,
        "log" => 0.017,
        "snag" => 0.027,
        "boulder" => 0.086,
        "stone" => 0.064,
        _ => return None,
    };
    Some([spacing, spacing * 2.8])
}

const FOOTER: u64 = 4 + 32 + MAGIC.len() as u64;

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub start: u64,
    pub length: u64,
    pub digest: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub size: u32,
    pub cutout: bool,
    pub region: Region,
}
impl Surface {
    // Every BC3 or BC5 block holds 16 texels in 16 bytes. Stop at a single block.
    pub fn levels(&self) -> u32 {
        self.size.ilog2() - 1
    }
    pub fn plane_bytes(&self) -> usize {
        (0..self.levels())
            .map(|n| ((self.size >> n) as usize).pow(2))
            .sum()
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub size: [u32; 2],
    pub diffuse: [[f32; 3]; 9],
    pub sun: [f32; 3],
    pub region: Region,
}
impl Probe {
    pub fn levels(&self) -> u32 {
        self.size[0].ilog2() + 1
    }
    pub fn bytes(&self) -> usize {
        (0..self.levels())
            .map(|n| 4 * (self.size[0] >> n).max(1) as usize * (self.size[1] >> n).max(1) as usize)
            .sum()
    }
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub material: String,
    pub vertices: u32,
    pub indices: u32,
}
impl Group {
    pub fn bytes(&self) -> usize {
        self.vertices as usize * STRIDE + self.indices as usize * 4
    }
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub groups: Vec<Group>,
    pub region: Region,
    #[serde(
        default,
        deserialize_with = "present_digest",
        skip_serializing_if = "Option::is_none"
    )]
    pub decoded_digest: Option<String>,
}

// Omission means raw. An explicit null must not opt a page out of verification.
fn present_digest<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

impl Page {
    pub fn decoded_digest(&self) -> &str {
        self.decoded_digest
            .as_deref()
            .unwrap_or(&self.region.digest)
    }

    pub fn decoded_bytes(&self) -> u64 {
        self.groups
            .iter()
            .map(|g| u64::from(g.vertices) * STRIDE as u64 + u64::from(g.indices) * 4)
            .sum()
    }

    pub fn triangles(&self) -> u32 {
        self.groups.iter().map(|g| g.indices / 3).sum()
    }
    pub fn check(&self, data: &[u8]) -> Result<()> {
        let mut rest = data;
        for g in &self.groups {
            let (part, tail) = rest.split_at_checked(g.bytes()).context("Short mesh")?;
            rest = tail;
            let (v, i) = part.split_at(STRIDE * g.vertices as usize);
            for a in v.as_chunks::<STRIDE>().0 {
                for k in [0, 4, 8, 20, 24] {
                    let value = f32::from_le_bytes(a[k..k + 4].try_into()?);
                    ensure!(value.abs() <= 512., "Invalid coordinate");
                }
            }
            ensure!(
                i.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|&b| u32::from_le_bytes(b) < g.vertices),
                "Mesh index out of bounds"
            );
        }
        ensure!(rest.is_empty(), "Unexpected mesh bytes");
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub levels: Vec<Page>,
}
#[derive(Default, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub materials: BTreeMap<String, Surface>,
    pub skies: BTreeMap<String, Probe>,
    pub models: BTreeMap<String, Model>,
}
impl Index {
    fn validate(&self, len: u64, compressed: bool) -> Result<()> {
        ensure!(
            (1..=64).contains(&self.materials.len())
                && (1..=4).contains(&self.skies.len())
                && (1..=160).contains(&self.models.len()),
            "Invalid library size"
        );
        let mut regions = vec![];
        for v in self.materials.values() {
            ensure!(
                matches!(v.size, 512 | 1024 | 2048 | 4096)
                    && v.region.length == 3 * v.plane_bytes() as u64,
                "Invalid material"
            );
            regions.push(&v.region);
        }
        for v in self.skies.values() {
            ensure!(
                v.size == [2048, 1024]
                    && v.region.length == v.bytes() as u64
                    && v.diffuse.iter().flatten().all(|c| c.abs() < 100.)
                    && v.sun.iter().all(|s| s.abs() <= 1.),
                "Invalid environment"
            );
            regions.push(&v.region);
        }
        let mut expanded = len;
        for model in self.models.values() {
            ensure!(
                (1..=3).contains(&model.levels.len())
                    && (0..3).all(|i| model.min[i] >= -64.
                        && model.max[i] <= 64.
                        && model.min[i] <= model.max[i]),
                "Invalid model bounds"
            );
            for page in &model.levels {
                ensure!(
                    (1..=16).contains(&page.groups.len())
                        && page
                            .groups
                            .iter()
                            .all(|g| self.materials.contains_key(&g.material)
                                && (3..=1_500_000).contains(&g.vertices)
                                && (3..=4_500_000).contains(&g.indices)
                                && g.indices.is_multiple_of(3)),
                    "Invalid material or draw range"
                );
                let decoded = page.decoded_bytes();
                ensure!(
                    decoded <= taktvale_mesh_codec::MAX_PAGE as u64,
                    "Invalid mesh size"
                );
                if let Some(digest) = &page.decoded_digest {
                    ensure!(
                        compressed
                            && page.region.length < decoded
                            && taktvale_mesh_codec::valid_extent(
                                decoded as usize,
                                page.region.length as usize
                            )
                            && digest.len() == 64
                            && digest.bytes().all(|b| b.is_ascii_hexdigit()),
                        "Invalid compressed mesh"
                    );
                    expanded += decoded - page.region.length;
                    ensure!(expanded <= MAX_FILE, "Decoded library exceeds budget");
                } else {
                    ensure!(page.region.length == decoded, "Invalid mesh size");
                }
                regions.push(&page.region);
            }
        }
        regions.sort_unstable_by_key(|r| r.start);
        let mut at = 0;
        for r in regions {
            ensure!(
                r.start == at
                    && r.digest.len() == 64
                    && r.digest.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid payload directory"
            );
            at += r.length;
        }
        ensure!(at == len, "Wrong payload length");
        Ok(())
    }
}

pub struct Pack {
    file: std::sync::Mutex<File>,
    pub index: Index,
    payload_bytes: u64,
    pub digest: String,
    pub bytes: u64,
}
impl Pack {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(
            std::fs::symlink_metadata(path)?.is_file(),
            "Expected a regular pack"
        );
        let mut file = File::open(path)?;
        let bytes = file.metadata()?.len();
        ensure!(
            (FOOTER..=MAX_FILE).contains(&bytes),
            "Pack too short or too large"
        );
        file.seek(SeekFrom::End(-(FOOTER as i64)))?;
        let mut end = [0; FOOTER as usize];
        file.read_exact(&mut end)?;
        let binary = &end[36..] == directory::MAGIC;
        let compressed = binary || &end[36..] == COMPRESSED_MAGIC;
        ensure!(compressed || &end[36..] == MAGIC, "Unknown pack version");
        let n = u32::from_le_bytes(end[0..4].try_into()?) as u64;
        ensure!(
            (1..=1 << 20).contains(&n) && n + FOOTER <= bytes,
            "Invalid pack directory"
        );
        let offset = bytes - n - FOOTER;
        file.seek(SeekFrom::Start(offset))?;
        let mut data = vec![0; n as usize];
        file.read_exact(&mut data)?;
        let hash = Sha256::digest(&data);
        ensure!(end[4..36] == hash[..], "Pack directory checksum mismatch");
        let index: Index = if binary {
            Index::from_binary(&data)?
        } else {
            serde_json::from_slice(&data)?
        };
        index.validate(offset, compressed)?;
        Ok(Self {
            file: std::sync::Mutex::new(file),
            payload_bytes: offset,
            index,
            digest: format!("{hash:x}"),
            bytes,
        })
    }
    pub fn read(&self, region: &Region) -> Result<Vec<u8>> {
        self.read_into(region, region.length, Vec::new())
    }

    pub(crate) fn surface_into(&self, surface: &Surface, buffer: Vec<u8>) -> Result<Vec<u8>> {
        self.read_into(&surface.region, surface.region.length, buffer)
    }

    fn read_into(&self, region: &Region, capacity: u64, mut data: Vec<u8>) -> Result<Vec<u8>> {
        ensure!(
            region.length <= capacity
                && capacity <= MAX_FILE
                && region.length <= self.bytes
                && region.start <= self.bytes - region.length,
            "Invalid pack range"
        );
        data.try_reserve_exact((capacity as usize).saturating_sub(data.len()))?;
        data.resize(region.length as usize, 0);
        let mut file = self
            .file
            .lock()
            .map_err(|_| anyhow::anyhow!("Pack reader failed"))?;
        file.seek(SeekFrom::Start(region.start))?;
        file.read_exact(&mut data)?;
        // Reading this range is complete. Hash its private snapshot without
        // holding the archive cursor while another reader seeks and reads.
        drop(file);
        ensure!(
            format!("{:x}", Sha256::digest(&data)) == region.digest,
            "Pack data checksum mismatch at {}",
            region.start
        );
        Ok(data)
    }
    pub fn geometry(&self, page: &Page) -> Result<Vec<u8>> {
        self.geometry_into(page, Vec::new())
    }

    /// Recycle an unneeded page. Only verified geometry returns to the caller.
    pub fn geometry_into(&self, page: &Page, buffer: Vec<u8>) -> Result<Vec<u8>> {
        let size = page.decoded_bytes();
        ensure!(
            size <= taktvale_mesh_codec::MAX_PAGE as u64,
            "Mesh exceeds page budget"
        );
        let mut data = self.read_into(&page.region, size, buffer)?;
        if let Some(digest) = &page.decoded_digest {
            let stored = data.len();
            data.resize(size as usize, 0);
            // Reuse a decoder on each loading thread without serializing
            // independent frame decompression behind the archive cursor.
            thread_local! {
                static DECODER: std::cell::RefCell<Option<taktvale_mesh_codec::Decoder>> = const { std::cell::RefCell::new(None) };
            }
            DECODER
                .with_borrow_mut(|slot| -> Result<()> {
                    if slot.is_none() {
                        *slot = Some(taktvale_mesh_codec::Decoder::new()?);
                    }
                    slot.as_mut().unwrap().expand(&mut data, stored)
                })
                .context("Expand mesh page")?;
            ensure!(
                format!("{:x}", Sha256::digest(&data)) == *digest,
                "Decoded mesh checksum mismatch at {}",
                page.region.start
            );
        }
        page.check(&data)?;
        Ok(data)
    }
    pub fn verify(&self) -> Result<()> {
        let mut buffer = Vec::new();
        for m in self.index.materials.values() {
            buffer = self.surface_into(m, buffer)?;
        }
        for s in self.index.skies.values() {
            buffer = self.read_into(&s.region, s.region.length, buffer)?;
        }
        for m in self.index.models.values() {
            for page in &m.levels {
                buffer = self.geometry_into(page, buffer)?;
            }
        }
        Ok(())
    }
    pub fn summary(&self) -> serde_json::Value {
        let mut total = [0u64; 3];
        for m in self.index.models.values() {
            for (i, v) in total.iter_mut().enumerate() {
                *v += u64::from(m.levels[i.min(m.levels.len() - 1)].triangles());
            }
        }
        serde_json::json!({"pack":self.digest,"bytes":self.bytes,"models":self.index.models.len(),
           "materials":self.index.materials.len(),"skies":self.index.skies.len(),"triangles":total})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn region(start: u64, length: u64) -> Region {
        Region {
            start,
            length,
            digest: "0".repeat(64),
        }
    }
    fn example() -> Index {
        let mut index = Index::default();
        let mut map = Surface {
            size: 512,
            cutout: false,
            region: region(0, 0),
        };
        map.region.length = map.plane_bytes() as u64 * 3;
        let mut env = Probe {
            size: [2048, 1024],
            diffuse: [[0.; 3]; 9],
            sun: [0., 1., 0.],
            region: region(map.region.length, 0),
        };
        env.region.length = env.bytes() as u64;
        let group = Group {
            material: "a".into(),
            vertices: 3,
            indices: 3,
        };
        let page = Page {
            decoded_digest: None,
            region: region(env.region.start + env.region.length, group.bytes() as u64),
            groups: vec![group],
        };
        index.models.insert(
            "m".into(),
            Model {
                min: [0.; 3],
                max: [1.; 3],
                levels: vec![page],
            },
        );
        index.materials.insert("a".into(), map);
        index.skies.insert("sky".into(), env);
        index
    }

    #[test]
    fn directory_is_bounded_exact_and_canonical() -> Result<()> {
        let mut index = example();
        let page = &index.models["m"].levels[0];
        let end = page.region.start + page.region.length;
        let raw = index.binary(end)?;
        let round_trip = Index::from_binary(&raw)?;
        assert_eq!(round_trip.binary(end)?, raw);
        assert_eq!(
            serde_json::to_vec(&round_trip)?,
            serde_json::to_vec(&index)?
        );
        for size in 0..raw.len() {
            assert!(Index::from_binary(&raw[..size]).is_err());
        }
        let mut bad = raw.clone();
        bad.push(0);
        assert!(Index::from_binary(&bad).is_err());
        for (offset, byte) in [
            (0, 65),
            (1, 5),
            (2, 161),
            (3, 1),
            (4, 65),
            (5, 255),
            (10, 2),
            (raw.len() - 11, 2),
            (raw.len() - 10, 17),
            (raw.len() - 9, 1),
        ] {
            let mut bad = raw.clone();
            bad[offset] = byte;
            assert!(Index::from_binary(&bad).is_err(), "byte {offset}");
        }
        let mut bad = raw.clone();
        let diffuse = 4 + 2 + 5 + 40 + 4 + 8;
        bad[diffuse..diffuse + 4].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(Index::from_binary(&bad).is_err());
        let mut bad = raw.clone();
        bad[raw.len() - 4..].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Index::from_binary(&bad)?.validate(end, true).is_err());
        let mut duplicate = raw.clone();
        duplicate[0] = 2;
        duplicate.splice(4..4, raw[4..51].iter().copied());
        assert!(Index::from_binary(&duplicate).is_err());
        let page = &mut index.models.get_mut("m").unwrap().levels[0];
        page.region.length = 48;
        let end = page.region.start + 48;
        page.decoded_digest = Some("af".repeat(32));
        let compressed = index.binary(end)?;
        let decoded = Index::from_binary(&compressed)?;
        assert_eq!(decoded.binary(end)?, compressed);
        assert_eq!(serde_json::to_vec(&index)?, serde_json::to_vec(&decoded)?);
        Ok(())
    }

    #[test]
    fn compressed_directory_bounds_decoded_payload_before_allocating() -> Result<()> {
        let mut x = example();
        let mut end = x.models.remove("m").unwrap().levels[0].region.start;
        for i in 0..15 {
            let mut model = example().models.remove("m").unwrap();
            let page = &mut model.levels[0];
            page.groups[0].vertices = 1_500_000;
            page.region = region(end, 16 * 1024);
            page.decoded_digest = Some("f".repeat(64));
            end += page.region.length;
            x.models.insert(format!("mesh{i}"), model);
            if i < 14 {
                x.validate(end, true)?;
            }
        }
        assert!(x.validate(end, true).is_err());
        let mut x = example();
        let page = &mut x.models.get_mut("m").unwrap().levels[0];
        page.decoded_digest = Some("c".repeat(64));
        let start = page.region.start;
        page.region.length = 24;
        assert!(x.validate(start + 24, true).is_err());
        x.models.get_mut("m").unwrap().levels[0].region.length = 48;
        x.validate(start + 48, true)?;
        assert!(x.validate(start + 48, false).is_err());
        let mut entry = serde_json::to_value(&x.models["m"].levels[0])?;
        entry["decoded_digest"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<Page>(entry).is_err());
        Ok(())
    }
    #[test]
    fn bounded_offsets_and_gpu_ranges() {
        let mut x = example();
        let p = &x.models["m"].levels[0];
        let n = p.region.start + p.region.length;
        x.validate(n, false).unwrap();
        assert!(x.validate(n - 1, false).is_err());
        let mut b = vec![0; p.region.length as usize];
        p.check(&b).unwrap();
        b[3 * STRIDE] = 3;
        assert!(p.check(&b).is_err());
        b[3 * STRIDE] = 0;
        b[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(p.check(&b).is_err());
        x.skies.get_mut("sky").unwrap().region.start += 1;
        assert!(x.validate(n, false).is_err());
        x.skies.get_mut("sky").unwrap().region.start -= 1;
        x.materials.get_mut("a").unwrap().size = u32::MAX;
        assert!(x.validate(n, false).is_err());
        x.materials.get_mut("a").unwrap().size = 512;
        x.models.get_mut("m").unwrap().levels[0].groups[0].material = "missing".into();
        assert!(x.validate(n, false).is_err());
    }
}
