//! Backend-independent Fir Creek input checks. A backend supplies actual readbacks.
#[path = "../../../viewer/src/forest_pack.rs"]
pub mod archive;
pub mod coverage;
pub mod fetch;
pub mod gradient;
#[cfg(test)]
mod tests;
pub mod texture;

use anyhow::{Context, Result, ensure};
use archive::Pack;
use fetch::Draw;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use texture::{Format, Readback, Texture};

pub trait Probe {
    /// Draw the indexed point fixture and return tightly packed RGBA32_UINT.
    fn draw(&mut self, draw: &Draw<'_>) -> Result<Vec<u8>>;
    /// Upload every layer; return both the copied bytes and the shader's typed loads.
    fn texture(&mut self, input: &Texture<'_>) -> Result<Readback>;
}

struct Check<'a> {
    probe: Option<&'a mut dyn Probe>,
    results: Vec<Value>,
    bytes: usize,
    levels: usize,
}

impl Check<'_> {
    fn check(&mut self, input: Texture<'_>) -> Result<()> {
        let mut hash = Sha256::new();
        let mut size = 0;
        for layer in &input.layers {
            hash.update(layer);
            size += layer.len();
        }
        let (error, samples) = if let Some(backend) = &mut self.probe {
            let got = backend
                .texture(&input)
                .with_context(|| format!("Reading {} {:?}", input.name, input.format))?;
            let error = input.verify(&got)?;
            let mut digest = Sha256::new();
            for value in got.samples.into_iter().flatten() {
                digest.update(value.to_le_bytes());
            }
            (Some(error), Some(format!("{:x}", digest.finalize())))
        } else {
            (None, None)
        };
        self.bytes += size;
        self.levels += input.mips as usize * input.layers.len();
        self.results
            .push(json!({"resource":input.name,"format":input.format,
            "size":[input.width,input.height,input.layers.len()],"mips":input.mips,
            "bytes":size,"sha256":format!("{:x}",hash.finalize()),"max_error":error,"typed_sha256":samples}));
        Ok(())
    }

    fn material(&mut self, pack: &Pack, keys: &[&str]) -> Result<()> {
        let map = |key: &str| {
            pack.index
                .materials
                .get(key)
                .with_context(|| format!("Missing material {key}"))
        };
        let surface = map(keys[0])?;
        let mut layers = Vec::new();
        for &key in keys {
            let next = map(key)?;
            ensure!(next.size == surface.size, "Different material dimensions");
            layers.push(pack.read(&next.region)?);
        }
        let plane = surface.plane_bytes();
        let key = keys.join("+");
        for skip in 0..=u32::from(surface.size >= 1024) {
            let side = surface.size >> skip;
            let omit = if skip == 0 {
                0
            } else {
                (surface.size * surface.size) as usize
            };
            let name = format!("{key}/{}", if skip == 0 { "full" } else { "lean" });
            for (p, format) in [Format::Bc3Srgb, Format::Bc5, Format::Bc3]
                .into_iter()
                .enumerate()
            {
                self.check(Texture {
                    name: &name,
                    format,
                    width: side,
                    height: side,
                    mips: surface.levels() - skip,
                    layers: layers
                        .iter()
                        .map(|data| &data[p * plane + omit..(p + 1) * plane])
                        .collect(),
                })?;
            }
        }
        Ok(())
    }
}

/// With no backend this only builds a CPU reference, never a GPU pass.
pub fn run(pack: &Pack, mut probe: Option<&mut dyn Probe>) -> Result<Value> {
    let page = pack
        .index
        .models
        .get("fir-0")
        .and_then(|m| m.levels.get(1))
        .context("Missing fir-0 level 1")?;
    ensure!(
        page.groups.iter().position(|g| g.material == "sprays") == Some(3),
        "Expected medium fir sprays at group 3"
    );
    let data = pack.geometry(page)?;
    let draw = Draw::new(page, &data)?;
    let expected = draw.expected()?;
    if let Some(driver) = &mut probe {
        fetch::verify(&expected, &driver.draw(&draw)?)?;
    }
    let mut check = Check {
        probe,
        results: Vec::new(),
        bytes: 0,
        levels: 0,
    };
    check.material(pack, &["sprays"])?;
    check.material(pack, &["trail", "litter", "river", "lichen"])?;
    for (name, sky) in &pack.index.skies {
        ensure!(name.len() <= 128, "Environment name too long");
        let data = pack.read(&sky.region)?;
        check.check(Texture {
            name,
            format: Format::Rgb9e5,
            width: sky.size[0],
            height: sky.size[1],
            mips: sky.levels(),
            layers: vec![&data],
        })?;
    }
    let verified = check.probe.is_some();
    Ok(
        json!({"version":1,"gpu_checked":verified,"pack":pack.digest,
        "vertex":{"model":"fir-0","level":1,"material":"sprays","page_sha256":page.decoded_digest(),
            "vertex_bytes":[draw.vertices.start,draw.vertices.end],"index_bytes":[draw.indices.start,draw.indices.end],
            "target":[fetch::WIDTH,draw.height],"sha256":format!("{:x}",Sha256::digest(&expected))},
        "texture_bytes":check.bytes,"subresources":check.levels,
        "typed_loads_checked": if verified {check.levels*texture::SAMPLES}else{0},
        "textures":check.results}),
    )
}
