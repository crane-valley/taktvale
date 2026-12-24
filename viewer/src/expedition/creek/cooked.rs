//! TVFC0001 is a client-side product. Its trusted manifest binds a TVF directory and
//! three separately verified sections. A player only needs one terrain resolution.
mod placements;
mod scene;
mod terrain;
#[cfg(test)]
mod tests;
mod timing;

use super::{
    Pack, Scene, Site,
    ground::{Geometry, Ground},
};
use crate::{
    forest_pack::fields::{Reader, Writer, publish},
    particles::Recipe,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::Mutex,
};

pub(super) use timing::compare;

const MAGIC: &[u8; 8] = b"TVFC0001";
const HEADER: usize = 8 + 32 + 3 * (4 + 32);
const MAX_METADATA: usize = 6 << 20;

struct Section {
    offset: u64,
    length: usize,
    hash: blake3::Hash,
}
impl Section {
    fn parse(r: &mut Reader<'_>, end: &mut u64, limit: usize) -> Result<Self> {
        let length = r.word()? as usize;
        ensure!((1..=limit).contains(&length), "Invalid site section size");
        let offset = *end;
        *end += length as u64;
        Ok(Self {
            offset,
            length,
            hash: blake3::Hash::from_bytes(r.take(32)?.try_into()?),
        })
    }
    fn read(&self, file: &mut File) -> Result<Vec<u8>> {
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = vec![0; self.length];
        file.read_exact(&mut bytes)?;
        ensure!(blake3::hash(&bytes) == self.hash, "Site checksum mismatch");
        Ok(bytes)
    }
}

pub(super) struct Terrain {
    file: Mutex<File>,
    levels: [Section; 2],
}
impl Terrain {
    pub(super) fn read(&self, lean: bool) -> Result<Geometry> {
        let bytes = {
            let mut file = self
                .file
                .lock()
                .map_err(|_| anyhow::anyhow!("Site lock failed"))?;
            self.levels[usize::from(lean)].read(&mut file)?
        };
        terrain::restore(&bytes, lean)
    }

    pub(super) fn verify(&self) -> Result<()> {
        for lean in [false, true] {
            self.read(lean)?;
        }
        Ok(())
    }
}

struct Ready {
    pack: String,
    recipe: Recipe,
    metadata: Vec<u8>,
    layout: usize,
    terrain: Terrain,
}
impl Ready {
    fn bind(&self, scene: &Scene, pack: &Pack) -> Result<placements::Layout> {
        ensure!(
            pack.digest == self.pack,
            "Cooked site requires another pack directory"
        );
        ensure!(
            pack.index.skies.contains_key(&scene.sky.probe),
            "Missing sky"
        );
        let data = placements::read(Reader(&self.metadata[self.layout..]), &pack.index)?;
        ensure!(
            scene
                .landmarks
                .values()
                .all(|p| data.props.contains_key(&p.model)),
            "Missing landmark in cooked site"
        );
        Ok(data)
    }
}

pub(super) struct Input {
    pub scene: Scene,
    ready: Option<Ready>,
}
impl From<Scene> for Input {
    fn from(scene: Scene) -> Self {
        Self { scene, ready: None }
    }
}
impl Input {
    pub(super) fn generates_layout(&self) -> bool {
        self.ready.is_none()
    }

    pub(super) fn open(path: &Path, expected: &str) -> Result<Self> {
        let expected =
            blake3::Hash::from_hex(expected).context("Expected a BLAKE3-256 site manifest hash")?;
        ensure!(
            std::fs::symlink_metadata(path)?.is_file(),
            "Expected a regular cooked site"
        );
        let mut file = File::open(path)?;
        let mut header = [0; HEADER];
        file.read_exact(&mut header)?;
        ensure!(blake3::hash(&header) == expected, "Wrong site manifest");
        let mut r = Reader(&header);
        ensure!(r.take(8)? == MAGIC, "Unknown site format");
        let pack = r.digest()?;
        let mut end = HEADER as u64;
        let meta = Section::parse(&mut r, &mut end, MAX_METADATA)?;
        let mut level = |lean| {
            let size = terrain::size(lean);
            let section = Section::parse(&mut r, &mut end, size)?;
            ensure!(section.length == size, "Wrong terrain size");
            Ok::<_, anyhow::Error>(section)
        };
        let levels = [level(false)?, level(true)?];
        r.end()?;
        ensure!(end == file.metadata()?.len(), "Short or trailing site data");
        let metadata = meta.read(&mut file)?;
        let mut r = Reader(&metadata);
        let scene = scene::read(&mut r)?;
        let recipe = Recipe::read_cooked(&mut r)?;
        let layout = metadata.len() - r.0.len();
        let terrain = Terrain {
            file: Mutex::new(file),
            levels,
        };
        Ok(Self {
            scene,
            ready: Some(Ready {
                pack,
                recipe,
                metadata,
                layout,
                terrain,
            }),
        })
    }

    pub(super) fn assemble(self, pack: Pack) -> Result<(Site, Option<Recipe>)> {
        let Self { scene, ready } = self;
        let Some(ready) = ready else {
            return Ok((Site::build(scene, pack)?, None));
        };
        let placements::Layout {
            props,
            obstacles,
            fire,
            light,
        } = ready.bind(&scene, &pack)?;
        Ok((
            Site {
                ground: Ground::new(&scene),
                scene,
                pack,
                props,
                obstacles,
                fire,
                light,
                cooked: Some(ready.terrain),
            },
            Some(ready.recipe),
        ))
    }
}

fn metadata(site: &Site, recipe: &Recipe) -> Result<Vec<u8>> {
    let mut w = Writer(Vec::with_capacity(4096 + site.count() * 64));
    scene::write(&mut w, &site.scene)?;
    recipe.write_cooked(&mut w)?;
    placements::write(&mut w, site)?;
    ensure!(w.0.len() <= MAX_METADATA, "Site metadata too large");
    Ok(w.0)
}

fn manifest(pack: &str, data: [&[u8]; 3]) -> Result<Vec<u8>> {
    let mut w = Writer(MAGIC.to_vec());
    w.digest(pack)?;
    for section in data {
        w.word(section.len().try_into()?);
        w.0.extend(blake3::hash(section).as_bytes());
    }
    Ok(w.0)
}

pub(super) fn write(path: &Path, site: &Site, recipe: &Recipe) -> Result<Value> {
    site.pack.verify()?;
    let meta = metadata(site, recipe)?;
    let full = terrain::bake(site.ground, false);
    let lean = terrain::bake(site.ground, true);
    let header = manifest(&site.pack.digest, [&meta, &full, &lean])?;
    let expected = blake3::hash(&header).to_hex().to_string();
    publish(
        path,
        |file| {
            for data in [&header, &meta, &full, &lean] {
                file.write_all(data)?;
            }
            Ok(())
        },
        |tmp| {
            let input = Input::open(tmp, &expected)?;
            let ready = input.ready.context("Missing cooked data")?;
            ready.bind(&input.scene, &site.pack)?;
            ready.terrain.verify()?;
            Ok(json!({
                "format":"TVFC0001","manifest_blake3_256":expected,
                "directory_sha256":site.pack.digest,"instances":site.count(),"obstacles":site.obstacles.len(),
                "bytes":HEADER+meta.len()+full.len()+lean.len(),
                "metadata_bytes":meta.len(),"full_bytes":full.len(),"lean_bytes":lean.len()
            }))
        },
    )
}
