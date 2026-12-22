//! Make a separate diagnostic input for the single-sample shadow draw.
use crate::{
    archive::{Group, Pack},
    write::Writer,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Control {
    Opaque,
    MipBands,
}

impl Control {
    pub(super) fn parse(kind: &std::ffi::OsStr) -> Result<Self> {
        match kind.to_str() {
            Some("opaque") => Ok(Self::Opaque),
            Some("mip-bands") => Ok(Self::MipBands),
            _ => anyhow::bail!("Expected opaque or mip-bands"),
        }
    }

    pub(super) fn apply(self, mut colour: &mut [u8], mut size: u32) {
        // A constant within each mip removes sensitivity to the sample position.
        // BC3 uses the first endpoint everywhere when all selector bits are zero.
        let mut alpha = 255;
        while size >= 4 {
            let (level, tail) = colour.split_at_mut((size * size) as usize);
            for block in level.as_chunks_mut::<16>().0 {
                block[..8].copy_from_slice(&[alpha, 0, 0, 0, 0, 0, 0, 0]);
            }
            if matches!(self, Self::MipBands) {
                alpha = 255 - alpha;
            }
            colour = tail;
            size >>= 1;
        }
        debug_assert!(colour.is_empty());
    }
}

pub(super) fn create(kind: Control, pack: &Pack, path: &Path) -> Result<Value> {
    let model = pack.index.models.get("fir-0").context("Missing fir-0")?;
    let pages = model.levels.get(..2).context("Missing fir-0 level 1")?;
    ensure!(
        pages[1]
            .groups
            .get(3)
            .is_some_and(|g| g.material == "sprays"),
        "Expected fir-0 level 1 group 3 to use sprays"
    );
    let sprays = &pack.index.materials["sprays"];
    ensure!(
        sprays.size == 2048 && sprays.cutout,
        "Expected the full sprays cutout"
    );
    let (sky, env) = pack.index.skies.first_key_value().context("Missing sky")?;
    let materials: BTreeSet<_> = pages
        .iter()
        .flat_map(|p| &p.groups)
        .map(|g| g.material.as_str())
        .collect();

    let mut writer = Writer::start(path).context("Create a new shadow control pack")?;
    for name in materials {
        let surface = &pack.index.materials[name];
        let mut bytes = pack.read(&surface.region)?;
        if name == "sprays" {
            kind.apply(&mut bytes[..surface.plane_bytes()], surface.size);
        }
        writer.texture(name, surface.size, surface.cutout, &bytes)?;
    }
    writer.sky(sky, env.diffuse, env.sun, &pack.read(&env.region)?)?;
    for page in pages {
        let groups = page
            .groups
            .iter()
            .map(|g| Group {
                material: g.material.clone(),
                vertices: g.vertices,
                indices: g.indices,
            })
            .collect();
        writer.mesh(
            "fir-0",
            [model.min, model.max],
            groups,
            &pack.geometry(page)?,
        )?;
    }
    let output = writer.finish(path)?;
    ensure!(
        output.index.models["fir-0"].levels[1].decoded_digest() == pages[1].decoded_digest(),
        "Control changed the shadow geometry"
    );
    Ok(json!({"version":1,"kind":kind,"input":pack.digest,
        "output":output.digest,"bytes":output.bytes,"page_sha256":pages[1].decoded_digest(),
        "source_sprays_sha256":sprays.region.digest,
        "control_sprays_sha256":output.index.materials["sprays"].region.digest}))
}

#[test]
fn shadow_controls_preserve_rgb_and_cover_the_last_bc3_block() {
    let original: [u8; 80] = std::array::from_fn(|i| i as u8);
    for (kind, tail_alpha) in [(Control::Opaque, 255), (Control::MipBands, 0)] {
        let mut data = original;
        kind.apply(&mut data, 8);
        for offset in (0..80).step_by(16) {
            let alpha = if offset >= 64 { tail_alpha } else { 255 };
            assert_eq!(data[offset..offset + 8], [alpha, 0, 0, 0, 0, 0, 0, 0]);
            assert_eq!(
                data[offset + 8..offset + 16],
                original[offset + 8..offset + 16]
            );
        }
    }
}
