mod archive;
mod cache;
mod codec;
mod cook;
mod import;
mod indexed;
mod tour;
mod worker;

use crate::{math::*, mesh::Mesh};
use anyhow::{Context, Result, bail, ensure};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub use archive::Archive;
pub use cache::Cache;
pub use cook::Build;
pub(crate) use import::boulder;

const MIB: usize = 1024 * 1024;
const MAX_PAGES: usize = 8192;
const MAX_LEAF: u32 = 16_384;
const MAX_ROOT: u32 = 800_000;
const MAX_FILE: u64 = 768 * MIB as u64;
const MAX_LIGHTS: usize = 24;
const PACKED: usize = 22;
const VERTEX: usize = 40;
const TRI: usize = 3 * VERTEX;
const SIGNATURE: &[u8; 8] = b"TVMESH01";
const INDEXED: &[u8; 8] = b"TVMESH02";
const MAX_DIR: usize = MIB;
const PREFIX: usize = 44;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Scene {
    Hunt,
    Tor,
    Camp,
    Lotus,
}
impl Scene {
    fn parse(name: &str) -> Result<Self> {
        match name {
            "hunt" => Ok(Self::Hunt),
            "tor" => Ok(Self::Tor),
            "camp" => Ok(Self::Camp),
            "lotus" => Ok(Self::Lotus),
            _ => bail!("Choose hunt, tor, camp or lotus"),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Hunt => "hunt",
            Self::Tor => "tor",
            Self::Camp => "camp",
            Self::Lotus => "lotus",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub budget: usize,
    pub pixels: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            budget: 24 * MIB,
            pixels: 2.,
        }
    }
}

impl Options {
    fn parse(mib: &str, px: &str) -> Result<Self> {
        let size: usize = mib.parse().context("Numeric MiB limit required")?;
        let pixels: f32 = px.parse().context("Numeric error threshold required")?;
        ensure!(
            size <= 128 && (0.25..=256.).contains(&pixels),
            "Use 0 to 128 MiB and 0.25 to 256 pixels"
        );
        Ok(Self {
            budget: size * MIB,
            pixels,
        })
    }
}

struct Selection {
    path: PathBuf,
    options: Options,
}
static SELECTION: OnceLock<Selection> = OnceLock::new();

pub fn configure(args: &[String]) -> Result<&[String]> {
    let [op, file, remaining @ ..] = args else {
        return Ok(args);
    };
    if op != "--mesh" {
        return Ok(args);
    }
    let mut rest = remaining;
    let (mut cache, mut error) = ("24", "2");
    loop {
        match rest {
            [k, v, tail @ ..] if k == "--cache-mib" => {
                cache = v;
                rest = tail;
            }
            [k, v, tail @ ..] if k == "--error-px" => {
                error = v;
                rest = tail;
            }
            _ => break,
        }
    }
    let selection = Selection {
        path: file.into(),
        options: Options::parse(cache, error)?,
    };
    if SELECTION.set(selection).is_err() {
        bail!("Geometry already configured")
    }
    Ok(rest)
}

pub fn load(scene: Scene) -> Result<Option<Mesh>> {
    let Some(choice) = SELECTION.get() else {
        return Ok(None);
    };
    let (mut root, archive) = Archive::open(&choice.path, choice.options)?;
    ensure!(
        scene == archive.scene,
        "Different scenery in the mesh archive"
    );
    root.archive = Some(Box::new(archive));
    Ok(Some(root))
}

pub fn run(args: &[String]) -> Result<()> {
    ensure!(
        SELECTION.get().is_none(),
        "Use mesh commands without --mesh"
    );
    match args {
        [op, scene] if op == "plan" => import::template(Scene::parse(scene)?),
        [op, obj, plan] if op == "analyze" => import::run(Path::new(obj), Path::new(plan), None),
        [op, obj, plan, out] if op == "import" => {
            import::run(Path::new(obj), Path::new(plan), Some(Path::new(out)))
        }
        [op, kind, path] if op == "cook" || op == "cook-indexed" => {
            cook::save(Scene::parse(kind)?, Path::new(path), op == "cook-indexed")
        }
        [op, path] if op == "inspect" || op == "verify" => {
            let (_, mut a) = Archive::open(Path::new(path), Options::default())?;
            println!(
                "{}",
                if op == "verify" {
                    a.verify()?
                } else {
                    a.info()
                }
            );
            Ok(())
        }
        [op, path, mib, px] if op == "tour" => tour::run(Path::new(path), Options::parse(mib, px)?),
        _ => bail!(
            "Expected mesh plan SCENE, mesh analyze OBJ PLAN, mesh import OBJ PLAN NEW_FILE, mesh cook|cook-indexed hunt|tor|camp|lotus NEW_FILE, mesh inspect|verify FILE, or mesh tour FILE MIB PIXELS"
        ),
    }
}

#[derive(Clone, Debug)]
struct Page {
    offset: u64,
    triangles: u32,
    indexed: Option<indexed::Layout>,
    digest: [u8; 32],
}
impl Page {
    fn wire(&self) -> usize {
        self.indexed
            .map_or(self.triangles as usize * 3 * PACKED, |v| v.bytes as usize)
    }
    fn resident(&self) -> usize {
        self.indexed.map_or(self.triangles as usize * TRI, |v| {
            v.vertices as usize * indexed::STRIDE + self.triangles as usize * 12
        })
    }
}

#[derive(Clone, Debug)]
struct Patch {
    base: Range<u32>,
    centre: V,
    radius: f32,
    error: [f32; 2],
    pages: [Page; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grade {
    Base,
    Middle,
    Fine,
    Native,
}
