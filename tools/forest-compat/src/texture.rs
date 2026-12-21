//! Native-format round trips and typed texture views have different failure modes.
use anyhow::{Result, ensure};
use serde::Serialize;

pub const SHADER: &str = include_str!("sample.wgsl");
pub const SAMPLES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Format {
    Bc3Srgb,
    Bc5,
    Bc3,
    Rgb9e5,
}

pub struct Texture<'a> {
    pub name: &'a str,
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub layers: Vec<&'a [u8]>,
}

pub struct Level<'a> {
    pub layer: u32,
    pub mip: u32,
    pub width: u32,
    pub height: u32,
    pub row_bytes: u32,
    pub bytes: &'a [u8],
}

pub struct Readback {
    /// Tightly packed bytes, mip changing fastest, then array layer.
    pub bytes: Vec<u8>,
    /// Sixteen RGBA float4 loads per subresource, in the same order.
    pub samples: Vec<[f32; 4]>,
}

impl Texture<'_> {
    pub fn levels(&self) -> impl Iterator<Item = Level<'_>> {
        self.layers
            .iter()
            .enumerate()
            .flat_map(move |(layer, &bytes)| {
                let mut rest = bytes;
                (0..self.mips).map(move |mip| {
                    let width = (self.width >> mip).max(1);
                    let height = (self.height >> mip).max(1);
                    // For the BC chains the smallest dimension is one full block.
                    let row_bytes = 4 * width;
                    let size = if self.format == Format::Rgb9e5 { 4 } else { 1 };
                    let (bytes, tail) = rest.split_at((width * height * size) as usize);
                    rest = tail;
                    Level {
                        layer: layer as u32,
                        mip,
                        width,
                        height,
                        row_bytes,
                        bytes,
                    }
                })
            })
    }

    pub(crate) fn verify(&self, got: &Readback) -> Result<f32> {
        let size: usize = self.layers.iter().map(|b| b.len()).sum();
        let count = self.layers.len() * self.mips as usize * SAMPLES;
        ensure!(
            got.bytes.len() == size,
            "{} {:?} payload {} != {size}",
            self.name,
            self.format,
            got.bytes.len()
        );
        ensure!(
            got.samples.len() == count,
            "{} {:?} sample count {} != {count}",
            self.name,
            self.format,
            got.samples.len()
        );
        let mut start = 0;
        let mut peak = 0f32;
        for (level, values) in self.levels().zip(got.samples.as_chunks::<SAMPLES>().0) {
            let end = start + level.bytes.len();
            let raw = &got.bytes[start..end];
            if let Some(i) = level.bytes.iter().zip(raw).position(|(x, y)| x != y) {
                anyhow::bail!(
                    "{} {:?} layer {} mip {} row {} byte {}: expected {}, got {}",
                    self.name,
                    self.format,
                    level.layer,
                    level.mip,
                    i / level.row_bytes as usize,
                    i % level.row_bytes as usize,
                    level.bytes[i],
                    raw[i]
                );
            }
            start = end;
            for (i, &actual) in values.iter().enumerate() {
                let expected = level.texel(self.format, i);
                for (c, (a, b)) in expected.into_iter().zip(actual).enumerate() {
                    // BC colour uses format-specific interpolation and sRGB expansion.
                    // Compare in 8-bit code units after re-encoding sampled linear RGB.
                    let error = match self.format {
                        Format::Rgb9e5 => (a - b).abs(),
                        Format::Bc3Srgb if c < 3 => (a - srgb(b)).abs(),
                        _ => (a - b * 255.).abs(),
                    };
                    let limit = if self.format == Format::Rgb9e5 {
                        0.
                    } else {
                        2.
                    };
                    ensure!(
                        b.is_finite() && error <= limit,
                        "{} {:?} layer {} mip {} sample {i} channel {c}: expected code {a}, sampled {b}, error {error}",
                        self.name,
                        self.format,
                        level.layer,
                        level.mip
                    );
                    peak = peak.max(error);
                }
            }
        }
        ensure!(start == size, "Unexpected texture tail");
        Ok(peak)
    }
}

fn srgb(v: f32) -> f32 {
    255. * if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}

impl Level<'_> {
    fn texel(&self, format: Format, i: usize) -> [f32; 4] {
        let x = (self.width / 8 * 4 + i as u32 % 4).min(self.width - 1);
        let y = (self.height / 8 * 4 + i as u32 / 4).min(self.height - 1);
        if format == Format::Rgb9e5 {
            let at = 4 * (x + y * self.width) as usize;
            let bits = u32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap());
            let scale = 2f32.powi((bits >> 27) as i32 - 24);
            let c = |n: u32| ((bits >> n) & 511) as f32 * scale;
            return [c(0), c(9), c(18), 1.];
        }
        let at = (y / 4 * self.row_bytes + x / 4 * 16) as usize;
        let block = &self.bytes[at..at + 16];
        let channel = |k: usize| {
            let b = u64::from_le_bytes(block[k..k + 8].try_into().unwrap());
            let (a, z) = ((b & 255) as f32, ((b >> 8) & 255) as f32);
            let j = ((b >> (16 + 3 * i)) & 7) as u8;
            match j {
                0 => a,
                1 => z,
                6 if a <= z => 0.,
                7 if a <= z => 255.,
                _ => a + (z - a) * f32::from(j - 1) / if a > z { 7. } else { 5. },
            }
        };
        if format == Format::Bc5 {
            return [channel(0), channel(8), 0., 255.];
        }
        let selector = (block[12 + i / 4] >> (2 * (i % 4))) & 3;
        let weight = [0., 1., 1. / 3., 2. / 3.][selector as usize];
        let rgb = |shift: u32, mask: u16| {
            let endpoint =
                |p: usize| ((u16::from_le_bytes([block[p], block[p + 1]]) >> shift) & mask) as f32;
            let (a, b) = (endpoint(8), endpoint(10));
            (a + (b - a) * weight) * 255. / mask as f32
        };
        [rgb(11, 31), rgb(5, 63), rgb(0, 31), channel(0)]
    }
}
