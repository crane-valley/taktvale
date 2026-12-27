//! Deterministic, tileable material generation for offline cooks.
//!
//! A recipe combines signed layers over a base surface. Coordinates are
//! top down. Normals point along positive Y towards the previous row.
//! See the crate example for a minimal, renderer-independent cook.
//!
//! ```
//! use taktvale_procedural::{Layer, Pattern, Recipe};
//! let fields = [Layer { pattern: Pattern::Noise, cells: 8,
//!     relief: 40, tint: 80, roughness: -20 }];
//! let map = Recipe { seed: 8, dark: [40, 45, 47], light: [115, 110, 109],
//!     height: 128, roughness: 200, relief_scale: 12, layers: &fields }.cook(256)?;
//! assert_eq!(map.len(), 256 * 256);
//! # Ok::<(), taktvale_procedural::Error>(())
//! ```

mod field;
mod presets;

/// Increment when the same input can produce different texels.
pub const REVISION: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub enum Pattern {
    /// Smooth, interpolated lattice values.
    Noise,
    /// Rounded grains with randomized radii, raised above a zero background.
    Grains,
    /// Long, split ridges running along the tile's vertical axis.
    Bark,
    /// Jittered mineral plates with recessed joints.
    Rock,
}

#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub pattern: Pattern,
    /// Cells across the tile, from 1 to half the size. Bark elongates
    /// its vertical features by using fewer rows.
    pub cells: u16,
    /// Signed change in height, palette position and perceptual roughness at full strength.
    /// Grains range from 0 to 1. All other patterns range from -1 to 1.
    pub relief: i16,
    pub tint: i16,
    pub roughness: i16,
}

/// All colours are sRGB bytes. Linear data channels use the full byte range.
#[derive(Clone, Copy, Debug)]
pub struct Recipe<'a> {
    pub seed: u32,
    pub dark: [u8; 3],
    pub light: [u8; 3],
    pub height: u8,
    pub roughness: u8,
    /// Vertical extent of the full height range in thousandths of the tile width.
    pub relief_scale: u8,
    /// One to sixteen layers. Order assigns independent seed streams.
    pub layers: &'a [Layer],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Texel {
    pub albedo: [u8; 3],
    /// Tangent-space +Y normal encoded as unsigned RGB.
    pub normal: [u8; 3],
    /// Local cavity approximation, not baked scene visibility.
    pub occlusion: u8,
    pub roughness: u8,
    pub height: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Size,
    Layers,
    Frequency,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Size => "expected a power-of-two tile edge from 4 to 4096",
            Self::Layers => "expected 1 to 16 material layers",
            Self::Frequency => "expected 1 to size/2 cells per layer",
        })
    }
}
impl std::error::Error for Error {}

impl Recipe<'_> {
    /// Cook one square tile in row-major order. Invalid budgets fail before allocation.
    pub fn cook(&self, size: usize) -> Result<Vec<Texel>, Error> {
        if !(4..=4096).contains(&size) || !size.is_power_of_two() {
            return Err(Error::Size);
        }
        if !(1..=16).contains(&self.layers.len()) {
            return Err(Error::Layers);
        }
        if self
            .layers
            .iter()
            .any(|l| !(1..=size / 2).contains(&usize::from(l.cells)))
        {
            return Err(Error::Frequency);
        }
        let mut tile = Vec::with_capacity(size * size);
        for y in 0..size {
            for x in 0..size {
                tile.push(self.sample(x, y, size));
            }
        }
        for y in 0..size {
            for x in 0..size {
                let (normal, occlusion) = shade(&tile, x, y, size, self.relief_scale);
                let dst = &mut tile[y * size + x];
                dst.normal = normal;
                dst.occlusion = occlusion;
            }
        }
        Ok(tile)
    }

    fn sample(&self, x: usize, y: usize, size: usize) -> Texel {
        let mut height = 0;
        let mut tint = 0;
        let mut roughness = 0;
        for (i, layer) in self.layers.iter().enumerate() {
            let seed = self.seed.wrapping_add((i as u32).wrapping_mul(0x9e3779b9));
            let v = field::sample(layer, seed, x, y, size);
            height += v * i32::from(layer.relief);
            tint += v * i32::from(layer.tint);
            roughness += v * i32::from(layer.roughness);
        }
        let byte = |base: u8, v: i32| (i32::from(base) + v / 256).clamp(0, 255) as u8;
        let t = i32::from(byte(128, tint));
        Texel {
            albedo: std::array::from_fn(|i| {
                ((i32::from(self.dark[i]) * (255 - t) + i32::from(self.light[i]) * t + 127) / 255)
                    as u8
            }),
            normal: [0; 3],
            occlusion: 255,
            roughness: byte(self.roughness, roughness),
            height: byte(self.height, height),
        }
    }
}

fn shade(tile: &[Texel], x: usize, y: usize, n: usize, scale: u8) -> ([u8; 3], u8) {
    let h = |u: usize, v: usize| i64::from(tile[(v % n) * n + u % n].height);
    let [left, right] = [h(x + n - 1, y), h(x + 1, y)];
    let [above, below] = [h(x, y + n - 1), h(x, y + 1)];
    let gain = i64::from(scale) * n as i64;
    let v = [
        (left - right) * gain,
        (below - above) * gain,
        2 * 255 * 1000,
    ];
    let length = v.iter().map(|a| a * a).sum::<i64>().isqrt();
    let normal = v.map(|a| ((255 * (a + length) + length) / (2 * length)) as u8);
    let cavity = (left + right + above + below - 4 * h(x, y)).max(0);
    let occlusion = 255 - (cavity * gain / (4 * 1000)).min(255) as u8;
    (normal, occlusion)
}

#[cfg(test)]
mod tests;
