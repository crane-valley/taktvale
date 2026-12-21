use super::*;
use codec::{hash, pack};
use std::{
    fs::File,
    io::{BufWriter, Write},
};

#[derive(Default)]
pub struct Build {
    chunks: Vec<Patch>,
    blobs: Vec<Vec<u8>>,
    failed: bool,
    indexed: bool,
}

impl Build {
    pub(super) fn new(indexed: bool) -> Box<Self> {
        Box::new(Self {
            indexed,
            ..Default::default()
        })
    }
}
impl Mesh {
    pub fn patch(&mut self, error: f32, draw: impl FnMut(&mut Mesh, Grade)) {
        self.graded_patch([error, error * 0.31], draw)
    }
    pub(super) fn graded_patch(&mut self, error: [f32; 2], mut draw: impl FnMut(&mut Mesh, Grade)) {
        if self.build.is_none() {
            draw(self, Grade::Native);
            return;
        }
        let start = self.count();
        draw(self, Grade::Base);
        let end = self.count();
        let mut middle = Self::default();
        let mut fine = Self::default();
        draw(&mut middle, Grade::Middle);
        draw(&mut fine, Grade::Fine);
        let build = self.build.as_mut().unwrap();
        if start == end
            || !start.is_multiple_of(3)
            || !end.is_multiple_of(3)
            || build.chunks.len() >= MAX_PAGES / 2
            || [&middle, &fine].iter().any(|m| {
                m.count() == 0
                    || !m.count().is_multiple_of(3)
                    || m.count() > MAX_LEAF * 3
                    || !m.lights.is_empty()
                    || !m.feet.is_empty()
            })
        {
            build.failed = true;
            return;
        }
        let mut lo = V(1e6, 1e6, 1e6);
        let mut hi = -lo;
        for bytes in [
            &self.data[start as usize * VERTEX..],
            &middle.data,
            &fine.data,
        ] {
            for v in bytes.as_chunks::<VERTEX>().0 {
                let q = codec::vector(v);
                lo = V(q.0.min(lo.0), q.1.min(lo.1), q.2.min(lo.2));
                hi = V(q.0.max(hi.0), q.1.max(hi.1), q.2.max(hi.2));
            }
        }
        let centre = (hi + lo) * 0.5;
        let radius = (hi - lo).length() * 0.5 + 0.14;
        let pages = [middle, fine].map(|m| {
            let bytes = pack(&m.data);
            let (bytes, indexed) = if build.indexed {
                let (wire, layout) = indexed::encode(&bytes);
                (wire, Some(layout))
            } else {
                (bytes, None)
            };
            let page = Page {
                indexed,
                triangles: m.count() / 3,
                offset: 0,
                digest: hash(&bytes),
            };
            build.blobs.push(bytes);
            page
        });
        build.chunks.push(Patch {
            base: start..end,
            centre,
            radius,
            error,
            pages,
        });
    }
}

fn word(d: &mut Vec<u8>, v: u32) {
    d.extend(v.to_le_bytes());
}
fn floats(d: &mut Vec<u8>, v: &[f32]) {
    for f in v {
        d.extend(f.to_le_bytes());
    }
}

fn encode(scene: Scene, mut m: Mesh, out: &mut impl Write) -> Result<()> {
    check_mesh(&m)?;
    let build = m.build.take().context("Missing mesh compiler state")?;
    let mut d = Vec::new();
    word(
        &mut d,
        match scene {
            Scene::Hunt => 1,
            Scene::Tor => 2,
            Scene::Camp => 3,
            Scene::Lotus => 4,
        },
    );
    word(&mut d, m.count() / 3);
    word(&mut d, m.lights.len() as u32);
    word(&mut d, build.chunks.len() as u32);
    let base = pack(&m.data);
    d.extend(hash(&base));
    for light in &m.lights {
        ensure!(
            light.spread == 0.,
            "The static archive only stores point lights"
        );
        floats(&mut d, &light.at.array());
        floats(&mut d, &[light.radius]);
        floats(&mut d, &light.tint.array());
        floats(&mut d, &[light.intensity]);
    }
    for patch in &build.chunks {
        word(&mut d, patch.base.start / 3);
        word(&mut d, patch.base.len() as u32 / 3);
        floats(&mut d, &patch.centre.array());
        floats(&mut d, &[patch.radius, patch.error[0], patch.error[1]]);
        for page in &patch.pages {
            word(&mut d, page.triangles);
            if let Some(layout) = page.indexed {
                word(&mut d, layout.vertices);
                word(&mut d, layout.bytes);
            }
            d.extend(page.digest);
        }
    }
    let total = PREFIX + d.len() + base.len() + build.blobs.iter().map(Vec::len).sum::<usize>();
    ensure!(
        d.len() <= MAX_DIR && total as u64 <= MAX_FILE,
        "Mesh archive too large"
    );
    out.write_all(if build.indexed { INDEXED } else { SIGNATURE })?;
    out.write_all(&(d.len() as u32).to_le_bytes())?;
    out.write_all(&hash(&d))?;
    out.write_all(&d)?;
    out.write_all(&base)?;
    for page in build.blobs {
        out.write_all(&page)?;
    }
    out.flush()?;
    Ok(())
}

pub fn save(scene: Scene, path: &Path, indexed: bool) -> Result<()> {
    ensure!(!path.try_exists()?, "Use a new archive path");
    let m = compile(scene, indexed);
    println!("{}", write_archive(scene, path, m)?);
    Ok(())
}

pub(super) fn compile(scene: Scene, indexed: bool) -> Mesh {
    let m = Mesh {
        build: Some(Build::new(indexed)),
        ..Mesh::default()
    };
    match scene {
        Scene::Hunt => crate::battle::arena::build(m),
        Scene::Tor => crate::world::Stage::compile(m),
        Scene::Camp => crate::camp::alder::build(m),
        Scene::Lotus => crate::lotus::build(m),
    }
}
pub(super) fn check_mesh(m: &Mesh) -> Result<()> {
    let build = m.build.as_ref().context("Missing mesh compiler state")?;
    ensure!(
        !build.failed
            && !build.chunks.is_empty()
            && m.count() / 3 <= MAX_ROOT
            && m.lights.len() <= MAX_LIGHTS,
        "Scene exceeds the bounded mesh profile"
    );
    let entry = if build.indexed { 120 } else { 104 };
    let dir = 48 + m.lights.len() * 32 + entry * build.chunks.len();
    let total = PREFIX
        + dir
        + (m.count() as usize) * PACKED
        + build.blobs.iter().map(Vec::len).sum::<usize>();
    ensure!(
        dir <= MAX_DIR && total as u64 <= MAX_FILE,
        "Mesh archive too large"
    );
    Ok(())
}
pub(super) fn write_archive(scene: Scene, path: &Path, m: Mesh) -> Result<serde_json::Value> {
    check_mesh(&m)?;
    let mut file = BufWriter::new(File::create_new(path)?);
    encode(scene, m, &mut file)?;
    file.get_ref().sync_all()?;
    drop(file);
    let (_, mut archive) = Archive::open(path, Options::default())?;
    archive.verify()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "taktvale-geometry-{}-{now}.tvm",
                std::process::id()
            ));
            File::create_new(&path).unwrap();
            Self(path)
        }
        fn open(&self, buf: &[u8]) -> Result<(Mesh, Archive)> {
            fs::write(&self.0, buf)?;
            Archive::open(&self.0, Options::default())
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn bake() -> Vec<u8> {
        bake_mode(false)
    }
    fn bake_mode(indexed: bool) -> Vec<u8> {
        let mut m = Mesh {
            build: Some(Box::new(Build {
                indexed,
                ..Default::default()
            })),
            ..Mesh::default()
        };
        m.sky();
        for shift in [0., 2.] {
            m.patch(0.43, |m, grade| {
                let c = match grade {
                    Grade::Base => 1,
                    Grade::Middle => 2,
                    _ => 3,
                };
                for j in 0..c {
                    let q = X * shift + Y * (j as f32 * 0.12);
                    m.tri([q, q + X, q + Z], Y, 0x81b463, crate::mesh::TURF);
                }
            });
        }
        let mut result = vec![];
        encode(Scene::Hunt, m, &mut result).unwrap();
        result
    }

    #[test]
    fn independent_page_damage_preserves_the_validated_root_and_peers() -> Result<()> {
        let mut bytes = bake();
        assert_eq!(bytes, bake());
        let fixture = Fixture::new();
        let (root, archive) = fixture.open(&bytes)?;
        let first = archive.chunks[0].pages[0].offset as usize;
        drop(archive);
        bytes[first] ^= 1;
        let (same, mut a) = fixture.open(&bytes)?;
        assert_eq!(same.data, root.data);
        let mut read = 0;
        assert!(archive::read_page(&mut a.file, &a.chunks[0], 0, &mut read).is_err());
        assert_eq!(read as usize, 2 * 3 * PACKED);
        assert_eq!(
            archive::read_page(&mut a.file, &a.chunks[0], 1, &mut read)?.bytes(),
            3 * TRI
        );
        assert_eq!(
            archive::read_page(&mut a.file, &a.chunks[1], 0, &mut read)?.bytes(),
            2 * TRI
        );
        drop(a);
        let (same, mut a) = fixture.open(&bytes[..first + 1])?;
        assert!(a.verify().is_err());
        assert_eq!(same.data, root.data);
        let mut read = 0;
        assert!(archive::read_page(&mut a.file, &a.chunks[0], 0, &mut read).is_err());
        assert_eq!(read, 1);
        Ok(())
    }

    #[test]
    fn verified_page_formats_agree_and_damage_is_local() -> Result<()> {
        let fixture = Fixture::new();
        let (base, mut a) = fixture.open(&bake())?;
        let original = a.verify()?;
        drop(a);
        let mut bytes = bake_mode(true);
        assert_eq!(bytes, bake_mode(true));
        let (same, mut a) = fixture.open(&bytes)?;
        assert_eq!(base.data, same.data);
        assert!(a.indexed);
        let info = a.verify()?;
        assert_eq!(info["version"], 2);
        assert_eq!(original["ordered_geometry"], info["ordered_geometry"]);
        let offset = a.chunks[0].pages[0].offset as usize;
        drop(a);
        bytes[offset] ^= 1;
        let (m, mut a) = fixture.open(&bytes)?;
        assert_eq!(base.data, m.data);
        assert!(a.verify().is_err());
        let mut read = 0;
        let other = archive::read_page(&mut a.file, &a.chunks[1], 1, &mut read)?;
        assert_eq!(other.bytes(), a.chunks[1].pages[1].resident());
        drop(a);
        let size = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        for (field, value) in [(84, 0), (84, 9999), (88, 1), (88, u32::MAX)] {
            let mut invalid = bytes.clone();
            invalid[PREFIX + field..PREFIX + field + 4].copy_from_slice(&value.to_le_bytes());
            let digest = hash(&invalid[PREFIX..PREFIX + size]);
            invalid[12..PREFIX].copy_from_slice(&digest);
            assert!(fixture.open(&invalid).is_err());
        }
        Ok(())
    }
    #[test]
    fn rejects_unknown_schema_invalid_directory_intervals_and_root() -> Result<()> {
        let buf = bake();
        let fixture = Fixture::new();
        let (_, a) = fixture.open(&buf)?;
        let end = a.chunks[0].pages[0].offset as usize;
        drop(a);
        for i in [0, 8, 27, PREFIX + 4, end - 1] {
            let mut changed = buf.clone();
            changed[i] ^= 1;
            assert!(fixture.open(&changed).is_err());
        }
        for n in [0, 10, PREFIX - 1, PREFIX, end - 1] {
            assert!(fixture.open(&buf[..n]).is_err());
        }
        let size = u32::from_le_bytes(buf[8..12].try_into().unwrap()) as usize;
        for (offset, value) in [
            (4, MAX_ROOT + 1),
            (8, 900),
            (12, u32::MAX),
            (48, 0),
            (52, u32::MAX),
            (56, f32::NAN.to_bits()),
            (80, MAX_LEAF + 1),
            (152, 1),
        ] {
            let mut forged = buf.clone();
            forged[PREFIX + offset..PREFIX + offset + 4].copy_from_slice(&value.to_le_bytes());
            let digest = hash(&forged[PREFIX..PREFIX + size]);
            forged[12..PREFIX].copy_from_slice(&digest);
            assert!(fixture.open(&forged).is_err(), "invalid field {offset}");
        }
        let mut extra = buf;
        extra.push(0);
        assert!(fixture.open(&extra).is_err());
        Ok(())
    }
    #[test]
    fn reject_malformed_vertices_and_out_of_patch_data() {
        let mut m = Mesh::default();
        m.tri([V::default(), X, Z], Y, 0xf4a359, crate::mesh::WOOD);
        let mut bytes = pack(&m.data);
        let bounds = Some((V::default(), 2.));
        let restored = codec::decode(&bytes, bounds).unwrap();
        assert_eq!(codec::vector(&restored[VERTEX..]), X);
        assert!(codec::decode(&bytes, Some((V::default(), 0.1))).is_err());
        assert!(codec::decode(&bytes[1..], bounds).is_err());
        assert!(codec::decode(&bytes, None).is_err());
        bytes[15] = 20;
        assert!(codec::decode(&bytes, bounds).is_err());
        bytes[15] = 1;
        bytes[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(codec::decode(&bytes, bounds).is_err());
    }
}
