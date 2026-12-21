//! A seekable file of material mip chains, sky probes and independent mesh levels.
//! Each byte range has its own digest so a loader need not read unseen geometry.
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
pub const STRIDE: usize = 36;
pub const MAX_FILE: u64 = 768 << 20;
/// Model-space grid widths of the two clustered TVFIR001 detail levels.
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
}
impl Page {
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
    fn validate(&self, len: u64) -> Result<()> {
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
                ensure!(
                    page.region.length <= 64 << 20
                        && page.groups.iter().map(|g| g.bytes() as u64).sum::<u64>()
                            == page.region.length,
                    "Invalid mesh size"
                );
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
        ensure!(&end[36..] == MAGIC, "Unknown pack version");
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
        let index: Index = serde_json::from_slice(&data)?;
        index.validate(offset)?;
        Ok(Self {
            file: std::sync::Mutex::new(file),
            index,
            digest: format!("{hash:x}"),
            bytes,
        })
    }
    pub fn read(&self, region: &Region) -> Result<Vec<u8>> {
        ensure!(
            region.length <= MAX_FILE && region.start <= self.bytes.saturating_sub(region.length),
            "Invalid pack range"
        );
        let mut file = self
            .file
            .lock()
            .map_err(|_| anyhow::anyhow!("Pack reader failed"))?;
        file.seek(SeekFrom::Start(region.start))?;
        let mut data = vec![0; region.length as usize];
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
        let data = self.read(&page.region)?;
        page.check(&data)?;
        Ok(data)
    }
    pub fn verify(&self) -> Result<()> {
        for m in self.index.materials.values() {
            self.read(&m.region)?;
        }
        for s in self.index.skies.values() {
            self.read(&s.region)?;
        }
        for m in self.index.models.values() {
            for page in &m.levels {
                self.geometry(page)?;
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
    fn bounded_offsets_and_gpu_ranges() {
        let mut x = example();
        let p = &x.models["m"].levels[0];
        let n = p.region.start + p.region.length;
        x.validate(n).unwrap();
        assert!(x.validate(n - 1).is_err());
        let mut b = vec![0; p.region.length as usize];
        p.check(&b).unwrap();
        b[3 * STRIDE] = 3;
        assert!(p.check(&b).is_err());
        b[3 * STRIDE] = 0;
        b[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(p.check(&b).is_err());
        x.skies.get_mut("sky").unwrap().region.start += 1;
        assert!(x.validate(n).is_err());
        x.skies.get_mut("sky").unwrap().region.start -= 1;
        x.materials.get_mut("a").unwrap().size = u32::MAX;
        assert!(x.validate(n).is_err());
        x.materials.get_mut("a").unwrap().size = 512;
        x.models.get_mut("m").unwrap().levels[0].groups[0].material = "missing".into();
        assert!(x.validate(n).is_err());
    }
}
