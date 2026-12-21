use super::*;
use crate::lighting::Lamp;
use codec::{Reader, decode, digest_hex, hash};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

pub(super) enum Payload {
    Flat(Vec<u8>),
    Indexed(indexed::Data),
}
impl Payload {
    pub fn bytes(&self) -> usize {
        match self {
            Self::Flat(raw) => raw.len(),
            Self::Indexed(data) => data.vertices.len() * indexed::STRIDE + data.order.len() * 4,
        }
    }
}

pub struct Archive {
    pub indexed: bool,
    root_hash: [u8; 32],
    pub(super) file: File,
    pub(super) scene: Scene,
    pub(super) id: String,
    pub(super) chunks: Vec<Patch>,
    pub(super) options: Options,
    pub(super) base: u32,
    end: u64,
}

impl Archive {
    pub fn open(path: &Path, options: Options) -> Result<(Mesh, Self)> {
        let mut file = File::open(path).context("Open the mesh archive")?;
        ensure!(
            file.metadata()?.is_file(),
            "Mesh input must be a regular file"
        );
        let mut prefix = [0; PREFIX];
        file.read_exact(&mut prefix)?;
        let mut start = Reader(&prefix);
        let indexed = match &start.bytes::<8>()? {
            SIGNATURE => false,
            INDEXED => true,
            _ => bail!("Unknown mesh archive"),
        };
        let dir_size = start.word()? as usize;
        ensure!(dir_size <= MAX_DIR, "Mesh directory too large");
        let digest = start.bytes::<32>()?;
        let mut dir = vec![0; dir_size];
        file.read_exact(&mut dir)?;
        ensure!(hash(&dir) == digest, "Damaged mesh directory");
        let mut r = Reader(&dir);
        let scene = match r.word()? {
            1 => Scene::Hunt,
            2 => Scene::Tor,
            3 => Scene::Camp,
            4 => Scene::Lotus,
            _ => bail!("Unknown mesh scene"),
        };
        let base = r.word()?;
        let lights = r.word()? as usize;
        let count = r.word()? as usize;
        ensure!(
            (1..=MAX_ROOT).contains(&base)
                && lights <= MAX_LIGHTS
                && (1..=MAX_PAGES / 2).contains(&count),
            "Mesh limits exceeded"
        );
        let root_hash = r.bytes()?;
        let mut m = Mesh::default();
        for _ in 0..lights {
            let lamp = Lamp {
                at: r.position()?,
                radius: r.float()?,
                tint: r.position()?,
                intensity: r.float()?,
                spread: 0.,
            };
            ensure!(
                lamp.radius > 0.
                    && lamp.radius <= 12.
                    && (0.0..=256.).contains(&lamp.intensity)
                    && lamp.tint.array().iter().all(|x| (0.0..=1.).contains(x)),
                "Invalid light"
            );
            m.lights.push(lamp);
        }
        let mut chunks = Vec::with_capacity(count);
        let mut previous = 1;
        let root_bytes = base as usize * 3 * PACKED;
        let mut end = (PREFIX + dir_size + root_bytes) as u64;
        for _ in 0..count {
            let first = r.word()?;
            let len = r.word()?;
            let next = first
                .checked_add(len)
                .context("Invalid triangle interval")?;
            ensure!(
                first >= previous && len > 0 && next <= base,
                "Invalid or overlapping base interval"
            );
            previous = next;
            let centre = r.position()?;
            let radius = r.float()?;
            let error = [r.float()?, r.float()?];
            ensure!(
                radius > 0. && error[0] > error[1] && error[1] > 0.,
                "Invalid patch bounds or thresholds"
            );
            let mut page = || -> Result<Page> {
                let triangles = r.word()?;
                ensure!(
                    (1..=MAX_LEAF).contains(&triangles),
                    "Invalid mesh page length"
                );
                let page = Page {
                    indexed: if indexed {
                        Some(indexed::Layout::read(&mut r, triangles)?)
                    } else {
                        None
                    },
                    triangles,
                    digest: r.bytes()?,
                    offset: end,
                };
                end += page.wire() as u64;
                ensure!(end <= MAX_FILE, "Mesh payload limit exceeded");
                Ok(page)
            };
            let pages = [page()?, page()?];
            chunks.push(Patch {
                base: first * 3..next * 3,
                centre,
                radius,
                error,
                pages,
            });
        }
        ensure!(
            r.0.is_empty() && file.metadata()?.len() <= end,
            "Unexpected mesh data"
        );
        let mut raw = vec![0; root_bytes];
        file.read_exact(&mut raw).context("Missing base geometry")?;
        ensure!(hash(&raw) == root_hash, "Damaged base geometry");
        m.data = decode(&raw, None)?;
        if scene == Scene::Lotus {
            m.pond = Some(crate::lotus::LEVEL);
        }
        for chunk in &chunks {
            let vertices =
                &m.data[chunk.base.start as usize * VERTEX..chunk.base.end as usize * VERTEX];
            ensure!(
                vertices.as_chunks::<VERTEX>().0.iter().all(|v| {
                    let d = codec::vector(v) - chunk.centre;
                    d.dot(d) <= chunk.radius * chunk.radius
                }),
                "Invalid base bounds"
            );
        }
        Ok((
            m,
            Self {
                indexed,
                root_hash,
                scene,
                id: digest_hex(&digest),
                file,
                chunks,
                options,
                base,
                end,
            },
        ))
    }

    pub fn verify(&mut self) -> Result<Value> {
        use sha2::{Digest, Sha256};
        let mut ordered = Sha256::new();
        ordered.update(self.root_hash);
        for (index, patch) in self.chunks.iter().enumerate() {
            for level in 0..2 {
                let data = read_page(&mut self.file, patch, level, &mut 0)
                    .with_context(|| format!("Invalid mesh page {}", index * 2 + level))?;
                let page = &patch.pages[level];
                ensure!(page.resident() == data.bytes(), "Invalid upload size");
                ordered.update(page.triangles.to_le_bytes());
                match data {
                    Payload::Flat(_) => ordered.update(page.digest),
                    Payload::Indexed(v) => ordered.update(hash(&v.ordered())),
                }
            }
        }
        let mut info = self.info();
        info["checked_pages"] = json!(self.chunks.len() * 2);
        info["ordered_geometry"] = json!(format!("{:x}", ordered.finalize()));
        Ok(info)
    }

    pub fn info(&self) -> Value {
        let peak = self.chunks.iter().fold(self.base, |acc, p| {
            acc - (p.base.len() / 3) as u32 + p.pages[1].triangles
        });
        let pages = || self.chunks.iter().flat_map(|p| &p.pages);
        let corners = pages().map(|p| u64::from(p.triangles) * 3).sum::<u64>();
        let vertices = pages()
            .map(|p| u64::from(p.indexed.map_or(p.triangles * 3, |v| v.vertices)))
            .sum::<u64>();
        let upload = pages().map(|p| p.resident() as u64).sum::<u64>();
        json!({"version":if self.indexed{2}else{1},"detail_corners":corners,"detail_vertices":vertices,
            "detail_upload_bytes":upload,"scene":self.scene.name(),"archive":self.id,"patches":self.chunks.len(),
            "pages":self.chunks.len()*2,"base_triangles":self.base,"base_bytes":self.base as usize*TRI,
            "fine_triangles":peak,"expected_file_bytes":self.end,
            "available_file_bytes":self.file.metadata().ok().map(|m|m.len())})
    }
}

pub(super) fn read_page(
    file: &mut File,
    patch: &Patch,
    level: usize,
    transferred: &mut u64,
) -> Result<Payload> {
    let page = &patch.pages[level];
    file.seek(SeekFrom::Start(page.offset))?;
    let mut bytes = Vec::with_capacity(page.wire());
    let read = file.take(page.wire() as u64).read_to_end(&mut bytes);
    *transferred += bytes.len() as u64;
    read?;
    ensure!(bytes.len() == page.wire(), "Missing mesh page");
    ensure!(codec::hash(&bytes) == page.digest, "Damaged mesh page");
    let bounds = (patch.centre, patch.radius);
    Ok(if let Some(layout) = page.indexed {
        Payload::Indexed(indexed::decode(&bytes, layout, page.triangles, bounds)?)
    } else {
        Payload::Flat(codec::decode(&bytes, Some(bounds))?)
    })
}
