//! Bake two orthogonal views, each split into a front and back layer, for distant conifers.
use crate::{
    material::{Pixel, Skin},
    mesh::{self, Part, Vertex},
    vector::{V, X, Y, Z},
};
use std::collections::BTreeMap;

const N: usize = 1024;
const PAD: f32 = 6.;
const BANDS: usize = 12;
const MARGIN: usize = 12;
type Profile = [[usize; 2]; BANDS + 1];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crowns {
    Sheets,
    Bands,
    Outline,
    Branches,
}

impl Crowns {
    pub fn parse(args: &[String]) -> anyhow::Result<Self> {
        match args {
            [] => Ok(Self::Sheets),
            [mode] if mode == "sheets" => Ok(Self::Sheets),
            [mode] if mode == "bands" => Ok(Self::Bands),
            [mode] if mode == "outline" => Ok(Self::Outline),
            [mode] if mode == "branches" => Ok(Self::Branches),
            _ => anyhow::bail!("Expected one distant fir mode: sheets, bands, outline or branches"),
        }
    }
}

struct Sheet {
    side: V,
    normal: V,
    left: f32,
    width: f32,
    back: f32,
    bottom: f32,
    height: f32,
    distance: f32,
    half: f32,
}
impl Sheet {
    fn project(&self, q: V) -> V {
        V(
            self.left + (q.dot(self.side) / self.width + 0.5) * (N as f32 * 0.25 - 2. * PAD),
            PAD + (1. - (q.1 - self.bottom) / self.height) * (N as f32 - 2. * PAD),
            q.dot(self.normal),
        )
    }
    fn vertex(&self, u: f32, v: f32) -> Vertex {
        let p = self.side * ((u - 0.5) * self.width)
            + Y * (self.bottom + v * self.height)
            + self.normal * self.distance;
        let pixel = self.project(p);
        Vertex::new(p, self.normal, [pixel.0 / N as f32, pixel.1 / N as f32])
    }

    fn rect(&self, part: &mut Part) {
        part.quad([
            self.vertex(0., 0.),
            self.vertex(1., 0.),
            self.vertex(0., 1.),
            self.vertex(1., 1.),
        ]);
    }

    fn profile(&self, atlas: &Skin) -> Profile {
        // Both endpoints of a strip must cover its widest row, including
        // the filter margin. Neighboring strips share the same edge.
        let mut limits = [[usize::MAX, 0]; BANDS + 1];
        let range = self.left as usize..self.back as usize;
        let pad = PAD as usize;
        let height = N - 2 * pad;
        for band in 0..BANDS {
            let top = pad + (band * height / BANDS).saturating_sub(MARGIN);
            let bottom = (pad + ((band + 1) * height).div_ceil(BANDS) + MARGIN).min(N - pad);
            let mut lo = range.end;
            let mut hi = range.start;
            for y in top..bottom {
                for i in range.clone() {
                    if atlas.pixels[y * N + i][0][3] != 0 {
                        lo = lo.min(i);
                        hi = hi.max(i + 1);
                    }
                }
            }
            if lo < hi {
                for limit in &mut limits[band..=band + 1] {
                    limit[0] = limit[0].min(lo.saturating_sub(MARGIN).max(range.start));
                    limit[1] = limit[1].max((hi + MARGIN).min(range.end));
                }
            }
        }
        limits.map(|[lo, hi]| {
            if lo < hi {
                [lo, hi]
            } else {
                [range.start, range.end]
            }
        })
    }

    fn bands(&self, part: &mut Part, limits: Profile) {
        let range = self.left as usize..self.back as usize;
        let start = part.vertices.len() as u32;
        for (j, edge) in limits.into_iter().rev().enumerate() {
            let v = j as f32 / BANDS as f32;
            part.vertices.extend(
                edge.map(|x| self.vertex((x - range.start) as f32 / range.len() as f32, v)),
            );
            if j > 0 {
                let base = start + (j as u32 - 1) * 2;
                part.indices.extend([0, 1, 2, 2, 1, 3].map(|i| base + i));
            }
        }
    }
    fn draw(&self, part: &Part, source: &Skin, target: &mut Skin, z: &mut [f32]) {
        for tri in part.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| part.vertices[i as usize]);
            let [p, q, r] = [a, b, c].map(|v| self.project(v.p));
            if self.half * (p.2 + q.2 + r.2) < 0. {
                continue;
            }
            let u = q - p;
            let v = r - p;
            let det = u.0 * v.1 - u.1 * v.0;
            if det.abs() < 0.00001 {
                continue;
            }
            let limit = |x: f32| x.ceil().clamp(0., N as f32) as usize;
            let x0 = p.0.min(q.0).min(r.0).floor().max(self.left) as usize;
            let x1 = limit(p.0.max(q.0).max(r.0).min(self.back));
            for j in p.1.min(q.1).min(r.1).floor().max(0.) as usize..limit(p.1.max(q.1).max(r.1)) {
                for i in x0..x1 {
                    let x = i as f32 + 0.5 - p.0;
                    let y = j as f32 + 0.5 - p.1;
                    let s = (x * v.1 - y * v.0) / det;
                    let t = (y * u.0 - x * u.1) / det;
                    if s < 0. || t < 0. || s + t > 1. {
                        continue;
                    }
                    let d = (p.2 + s * u.2 + t * v.2) * self.half;
                    let k = j * N + i;
                    if d <= z[k] {
                        continue;
                    }
                    let uv =
                        std::array::from_fn(|i| a.uv[i] * (1. - s - t) + b.uv[i] * s + c.uv[i] * t);
                    let [mut colour, _, arm] = source.point(uv);
                    if colour[3] < 88 {
                        continue;
                    }
                    colour[3] = 255;
                    target.pixels[k] = [colour, [128, 128, 255, 255], arm];
                    z[k] = d;
                }
            }
        }
    }
}
pub fn bake(
    key: &str,
    parts: &[Part],
    skins: &BTreeMap<String, Skin>,
    crowns: Crowns,
) -> (Part, Skin) {
    let [lo, hi] = mesh::bounds(parts);
    let mut cuts = Part::empty(key);
    let black: Pixel = [0; 4];
    let mut atlas = Skin {
        size: N,
        cutout: true,
        pixels: vec![[black, [128, 128, 255, 255], [200, 220, 0, 255]]; N * N],
    };
    let mut z = vec![f32::NEG_INFINITY; N * N];
    for i in 0..4 {
        let k = if i < 2 { 0 } else { 2 };
        let axis = if k == 0 { X } else { -Z };
        let half = if i % 2 == 0 { -1. } else { 1. };
        let side = N as f32 * 0.25;
        let plane = Sheet {
            side: axis,
            normal: axis.cross(Y),
            left: i as f32 * side + PAD,
            back: (i + 1) as f32 * side - PAD,
            width: 2. * lo[k].abs().max(hi[k].abs()),
            bottom: lo[1],
            height: hi[1] - lo[1],
            distance: half * (hi[2 - k] - lo[2 - k]) * 0.095,
            half,
        };
        for p in parts {
            plane.draw(p, &skins[&p.key], &mut atlas, &mut z);
        }
        match crowns {
            Crowns::Outline => plane.bands(&mut cuts, plane.profile(&atlas)),
            Crowns::Bands => plane.bands(
                &mut cuts,
                [[plane.left as usize, plane.back as usize]; BANDS + 1],
            ),
            Crowns::Sheets | Crowns::Branches => plane.rect(&mut cuts),
        }
    }
    (cuts, atlas)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Sheet {
        Sheet {
            side: -Z,
            normal: X,
            left: 3. * N as f32 / 4. + PAD,
            back: N as f32 - PAD,
            width: 7.,
            bottom: -0.2,
            height: 19.,
            distance: -0.8,
            half: -1.,
        }
    }

    fn empty() -> Skin {
        Skin {
            size: N,
            cutout: true,
            pixels: vec![[[0; 4]; 3]; N * N],
        }
    }

    #[test]
    fn every_strip_preserves_its_edge_texels_and_gutter() {
        let sheet = panel();
        let lo = sheet.left as usize;
        let hi = sheet.back as usize;
        let pad = PAD as usize;
        let mut atlas = empty();
        for y in pad..N - pad {
            atlas.pixels[y * N + lo - 1][0][3] = 255;
        }
        assert_eq!(sheet.profile(&atlas), [[lo, hi]; BANDS + 1]);

        // Force extrema immediately above and below fractional band boundaries.
        let mut samples = vec![];
        let height = N - 2 * pad;
        for y in 0..height {
            let x = if y == 0 {
                lo
            } else if y + 1 == height {
                hi - 1
            } else {
                lo + 64 + y * 31 % 92
            };
            atlas.pixels[(pad + y) * N + x][0][3] = 1;
            samples.push((x, y));
        }
        let edges = sheet.profile(&atlas);
        assert!(edges.iter().any(|[a, b]| *a > lo && *b < hi));
        for (x, y) in samples {
            for row in y.saturating_sub(MARGIN)..=(y + MARGIN).min(height - 1) {
                let first = row * BANDS / height;
                let last = ((row + 1) * BANDS).div_ceil(height);
                for &[a, b] in &edges[first..=last] {
                    assert!(a >= lo && a <= lo.max(x - MARGIN));
                    assert!(b <= hi && b >= hi.min(x + 1 + MARGIN));
                }
            }
        }
    }

    #[test]
    fn joined_rows_keep_uv_projection_and_quad_winding() {
        let sheet = panel();
        let mut part = Part::empty("test");
        sheet.rect(&mut part);
        let rows = std::array::from_fn(|i| [800 + i, 950 + i]);
        sheet.bands(&mut part, rows);
        assert_eq!(part.indices.len(), 6 + 6 * BANDS);
        assert_eq!(part.vertices.len(), 4 + 2 * (BANDS + 1));
        for (band, indices) in part.indices[6..].chunks_exact(6).enumerate() {
            let start = 4 + 2 * band as u32;
            assert_eq!(indices, [0, 1, 2, 2, 1, 3].map(|i| i + start));
            for triangle in indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|i| part.vertices[i as usize].p);
                assert!((b - a).cross(c - a).dot(sheet.normal) > 0.);
            }
        }
        for (pair, row) in part.vertices[4..]
            .chunks_exact(2)
            .zip(rows.into_iter().rev())
        {
            for (v, x) in pair.iter().zip(row) {
                assert!((v.uv[0] * N as f32 - x as f32).abs() < 0.001);
                assert_eq!(v.n.array(), sheet.normal.array());
                assert_eq!(v.uv[1], sheet.project(v.p).1 / N as f32);
            }
        }
        assert!(part.vertices[4].uv[1] > part.vertices.last().unwrap().uv[1]);
    }

    #[test]
    fn crown_variants_are_explicit() {
        assert_eq!(Crowns::parse(&[]).unwrap(), Crowns::Sheets);
        for (s, v) in [
            ("sheets", Crowns::Sheets),
            ("outline", Crowns::Outline),
            ("bands", Crowns::Bands),
            ("branches", Crowns::Branches),
        ] {
            assert_eq!(Crowns::parse(&[s.into()]).unwrap(), v);
        }
        assert!(Crowns::parse(&["unknown".into()]).is_err());
        assert!(Crowns::parse(&["outline".into(), "sheets".into()]).is_err());
    }
}
