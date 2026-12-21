//! Bake two orthogonal views, each split into a front and back layer, for distant conifers.
use crate::{
    material::{Pixel, Skin},
    mesh::{self, Part, Vertex},
    vector::{V, X, Y, Z},
};
use std::collections::BTreeMap;

const N: usize = 1024;
const PAD: f32 = 6.;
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
    fn rect(&self, part: &mut Part) {
        let vertex = |u: f32, v: f32| {
            let p = self.side * ((u - 0.5) * self.width)
                + Y * (self.bottom + v * self.height)
                + self.normal * self.distance;
            let pixel = self.project(p);
            Vertex::new(p, self.normal, [pixel.0 / N as f32, pixel.1 / N as f32])
        };
        part.quad([
            vertex(0., 0.),
            vertex(1., 0.),
            vertex(0., 1.),
            vertex(1., 1.),
        ]);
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
pub fn bake(key: &str, parts: &[Part], skins: &BTreeMap<String, Skin>) -> (Part, Skin) {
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
        plane.rect(&mut cuts);
    }
    (cuts, atlas)
}
