use crate::{blocks, sources::Sources, write::Writer};
use anyhow::{Context, Result, ensure};
use std::io::Cursor;

pub type Pixel = [u8; 4];
pub type Sample = [Pixel; 3];
pub struct Skin {
    pub size: usize,
    pub pixels: Vec<Sample>,
    pub cutout: bool,
}

fn square(src: Vec<Pixel>, w: usize, h: usize) -> Vec<Pixel> {
    if w == h {
        return src;
    }
    // The linen maps are 1024 by 1026. Retain the entire repeat, including its seam.
    (0..w * w)
        .map(|i| {
            let y = (i / w) as f32 * (h - 1) as f32 / (w - 1) as f32;
            let a = &src[y.floor() as usize * w + i % w];
            let b = &src[(y.ceil() as usize).min(h - 1) * w + i % w];
            std::array::from_fn(|c| {
                (a[c] as f32 + (b[c] as f32 - a[c] as f32) * y.fract()).round() as u8
            })
        })
        .collect()
}
fn png(data: &[u8]) -> Result<(usize, Vec<Pixel>)> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    ensure!(
        matches!(
            (info.width, info.height),
            (1024, 1024 | 1026) | (2048, 2048)
        ),
        "Unexpected source size"
    );
    let mut bytes = vec![0; reader.output_buffer_size().context("PNG is too large")?];
    let frame = reader.next_frame(&mut bytes)?;
    ensure!(
        frame.bit_depth == png::BitDepth::Eight,
        "Expected 8-bit channels"
    );
    let image = bytes[..frame.buffer_size()]
        .chunks_exact(frame.color_type.samples())
        .map(|p| match p {
            [r, g, b, ..] => [*r, *g, *b, 255],
            _ => [p[0], p[0], p[0], 255],
        })
        .collect();
    Ok((
        frame.width as usize,
        square(image, frame.width as usize, frame.height as usize),
    ))
}
impl Skin {
    pub fn read(src: &Sources, id: &str, stem: &str, mask: bool, height: bool) -> Result<Self> {
        let component = |name: &str| -> Result<_> {
            let file = if stem.is_empty() {
                match name {
                    "diff" => "Diffuse",
                    "alpha" => "Alpha",
                    other => other,
                }
                .to_string()
            } else {
                format!("{stem}_{name}")
            };
            png(&src.read(id, &format!("{file}.png"))?)
                .with_context(|| format!("Reading {id}/{file}"))
        };
        let (size, base) = component("diff")?;
        let mut pixels: Vec<_> = base
            .into_iter()
            .map(|rgba| [rgba, [0; 4], [0; 4]])
            .collect();
        for (name, target) in [("nor_gl", 1), ("arm", 2), ("alpha", 0), ("Displacement", 2)] {
            if (name == "alpha" && !mask) || (name == "Displacement" && !height) {
                continue;
            }
            let (n, layer) = component(name)?;
            ensure!(
                size == n && pixels.len() == layer.len(),
                "Mismatched texture channels for {id}"
            );
            for (dst, p) in pixels.iter_mut().zip(layer) {
                if matches!(name, "alpha" | "Displacement") {
                    dst[target][3] = p[0];
                } else {
                    dst[target] = p;
                }
            }
        }
        Ok(Self {
            size,
            pixels,
            cutout: mask,
        })
    }
    pub fn point(&self, uv: [f32; 2]) -> Sample {
        let [x, y] = uv
            .map(|u| ((u * self.size as f32).floor() as i32).rem_euclid(self.size as i32) as usize);
        self.pixels[y * self.size + x]
    }
    fn chain(&self, k: usize) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.size * self.size * 4 / 3);
        let mut n = self.size;
        let mut texels: Vec<_> = self.pixels.iter().map(|p| p[k]).collect();
        // Preserve fine leaf coverage at a half-opacity cut. Keep the unscaled mip for the next reduction.
        let coverage = if self.cutout && k == 0 {
            texels.iter().filter(|p| p[3] >= 128).count()
        } else {
            0
        };
        loop {
            if coverage > 0 && n < self.size {
                let mut corrected = texels.clone();
                let mut hist = [0usize; 256];
                for c in &corrected {
                    hist[c[3] as usize] += 1;
                }
                let target = (coverage * n * n / (self.size * self.size)).max(1);
                let mut sum = 0;
                let t = (16..=255)
                    .rev()
                    .find(|&a| {
                        sum += hist[a];
                        sum >= target
                    })
                    .unwrap_or(16);
                let gain = (128. / t as f32).clamp(0.95, 3.2);
                for p in &mut corrected {
                    p[3] = (p[3] as f32 * gain + 0.5) as u8;
                }
                blocks::level(&corrected, n, false, &mut bytes);
            } else {
                blocks::level(&texels, n, k == 1, &mut bytes);
            }
            if n == 4 {
                break;
            }
            let mut next = Vec::with_capacity(n * n / 4);
            for row in texels.chunks_exact(2 * n) {
                for i in (0..n).step_by(2) {
                    let q = [row[i], row[i + 1], row[i + n], row[i + n + 1]];
                    next.push(reduce(q, k));
                }
            }
            texels = next;
            n /= 2;
        }
        bytes
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!(
            self.pixels.len() == self.size * self.size,
            "Incorrect source length"
        );
        let blob = std::thread::scope(|s| {
            let normal = s.spawn(|| self.chain(1));
            let orm = s.spawn(|| self.chain(2));
            let mut data = self.chain(0);
            data.extend(normal.join().unwrap());
            data.extend(orm.join().unwrap());
            data
        });
        Ok(blob)
    }
    pub fn write(&self, out: &mut Writer, name: &str) -> Result<()> {
        out.texture(name, self.size as u32, self.cutout, &self.encode()?)
    }
}
fn reduce(q: [Pixel; 4], k: usize) -> Pixel {
    let mut p = [0; 4];
    let mut weights = 0u32;
    let mut sums = [0u32; 4];
    for texel in q {
        let w = u32::from(texel[3]).max(1);
        weights += w;
        for c in 0..4 {
            let v = u32::from(texel[c]);
            sums[c] += if k == 0 && c < 3 { v * v * w } else { v };
        }
    }
    for c in 0..4 {
        p[c] = if k == 0 && c < 3 {
            ((sums[c] as f32 / weights as f32).sqrt() + 0.5) as u8
        } else {
            ((sums[c] + 2) / 4) as u8
        };
    }
    p
}

pub fn trail(src: &Sources, seed: Option<u32>) -> Result<Skin> {
    match seed {
        Some(seed) => crate::procedural::trail(seed),
        None => Skin::read(src, "forest_ground_06", "", false, true),
    }
}

pub fn terrain(src: &Sources, out: &mut Writer, seed: Option<u32>) -> Result<()> {
    trail(src, seed)?.write(out, "trail")?;
    for (id, name, height) in [
        ("forest_leaves_02", "litter", true),
        ("river_small_rocks", "river", true),
        ("mossy_rock", "lichen", true),
        ("rough_linen", "linen", false),
    ] {
        Skin::read(src, id, "", false, height)?.write(out, name)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_first_and_last_rows() {
        let v = (0..15).map(|i| [i; 4]).collect();
        let out = square(v, 3, 5);
        assert_eq!(out.len(), 9);
        assert_eq!([out[0], out[4], out[8]], [[0; 4], [7; 4], [14; 4]]);
    }
    #[test]
    fn avoid_bleeding_black_into_a_thin_leaf() {
        let q = [[180, 255, 60, 255], [0; 4], [0; 4], [0; 4]];
        let r = reduce(q, 0);
        assert!(r[0] >= 178 && r[1] >= 253 && r[2] >= 59);
        assert_eq!(r[3], 64);
        assert_eq!(reduce(q, 2), [45, 64, 15, 64]);
    }
}
