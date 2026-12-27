//! Project-owned palette and packing for one optional terrain surface.
use crate::{archive::Pack, material::Skin};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::path::Path;
use taktvale_procedural::{Layer, Pattern, REVISION, Recipe};

const NAME: &str = "trail";

const SIZE: usize = 2048;

pub fn trail(seed: u32) -> Result<Skin> {
    let size = SIZE;
    let mut layers = Vec::new();
    for (cells, relief, tint, roughness) in [
        (5, 25, 32, -10),
        (13, 15, 24, -8),
        (39, 13, 34, -16),
        (117, 12, 32, -12),
        (291, 9, 30, -10),
        (820, 12, 38, -14),
    ] {
        layers.push(Layer {
            pattern: Pattern::Noise,
            cells,
            relief,
            tint,
            roughness,
        });
    }
    for (cells, relief, tint, roughness) in
        [(46, 45, 84, -36), (135, 31, 67, -24), (380, 18, 52, -14)]
    {
        layers.push(Layer {
            pattern: Pattern::Grains,
            cells,
            relief,
            tint,
            roughness,
        });
    }
    let recipe = Recipe {
        seed,
        dark: [40, 26, 13],
        light: [129, 105, 78],
        height: 76,
        roughness: 245,
        relief_scale: 9,
        layers: &layers,
    };
    let pixels = recipe
        .cook(size)?
        .into_iter()
        .map(|t| {
            let [r, g, b] = t.albedo;
            let [x, y, z] = t.normal;
            [
                [r, g, b, 255],
                [x, y, z, 255],
                [t.occlusion, t.roughness, 0, t.height],
            ]
        })
        .collect();
    Ok(Skin {
        size,
        pixels,
        cutout: false,
    })
}

pub fn recook(source: &Path, target: &Path, seed: u32) -> Result<serde_json::Value> {
    let pack = Pack::open(source)?;
    let original = pack
        .index
        .materials
        .get(NAME)
        .context("Missing trail material")?;
    ensure!(
        !original.cutout && original.size == SIZE as u32,
        "Expected an opaque 2048 trail"
    );
    let before = original.region.digest.clone();
    let bytes = trail(seed)?.encode()?;
    let after = format!("{:x}", Sha256::digest(&bytes));
    let report = pack.replace_surface(NAME, &bytes, target)?;
    Ok(
        serde_json::json!({"material":NAME,"recipe":"trail-1","generator":REVISION,
        "seed":seed,"before":before,"after":after,"library":report}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_channels_survive_the_block_encoder() -> Result<()> {
        let src = crate::sources::Sources::new(Path::new(""))?;
        assert!(crate::material::trail(&src, None).is_err());
        let skin = crate::material::trail(&src, Some(181036))?;
        assert!(
            skin.pixels
                .iter()
                .all(|p| p[0][3] == 255 && p[1][2] >= 128 && p[2][2] == 0)
        );
        let bytes = skin.encode()?;
        assert_eq!(bytes.len(), 16_777_200);
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            "3fd4fc8672494569698705c6b2ce2366cd9db1af7019fa5cf4f0653905007755"
        );
        Ok(())
    }
}
