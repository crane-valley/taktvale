use super::{Mesh, V, X, Y, Z};
use std::f32::consts::TAU;

#[derive(Clone)]
pub struct Noise(u32);

impl Noise {
    pub fn seed(v: u32) -> Self {
        Self(v)
    }
    #[allow(
        clippy::should_implement_trait,
        reason = "The deterministic sampler never exhausts and returns a value directly"
    )]
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.0 >> 8) as f32) / 16777216.
    }
    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }
    pub fn choice(&mut self, set: &[u32]) -> u32 {
        set[(self.next() * set.len() as f32) as usize]
    }
}

impl Mesh {
    pub fn vertex(&mut self, p: V, n: V, c: V, m: f32) {
        let record = [p.0, p.1, p.2, n.0, n.1, n.2, c.0, c.1, c.2, m].map(f32::to_ne_bytes);
        self.data.extend_from_slice(record.as_flattened());
    }
    pub fn tri(&mut self, points: [V; 3], out: V, colour: u32, material: f32) {
        self.tri_rgb(points, out, V::rgb(colour), material);
    }
    /// Store the supplied floating-point tint directly in the vertex stream.
    pub fn tri_rgb(&mut self, points: [V; 3], out: V, colour: V, material: f32) {
        let [a, b, c] = points;
        let mut n = (b - a).cross(c - a).unit();
        if n.dot(out) < 0. {
            n = -n;
        }
        for p in points {
            self.vertex(p, n, colour, material);
        }
    }
    pub fn quad(&mut self, points: [V; 4], out: V, c: u32, m: f32) {
        self.quad_rgb(points, out, V::rgb(c), m);
    }
    pub fn quad_rgb(&mut self, points: [V; 4], out: V, c: V, m: f32) {
        let [a, b, d, e] = points;
        self.tri_rgb([a, b, d], out, c, m);
        self.tri_rgb([a, d, e], out, c, m);
    }
    pub fn block(&mut self, centre: V, size: V, c: u32, m: f32) {
        self.block_rgb(centre, size, V::rgb(c), m);
    }
    pub fn block_rgb(&mut self, centre: V, size: V, c: V, m: f32) {
        self.box_axes_rgb(centre, X * size.0, Y * size.1, Z * size.2, c, m);
    }
    pub fn box_axes(&mut self, centre: V, x: V, y: V, z: V, c: u32, m: f32) {
        self.box_axes_rgb(centre, x, y, z, V::rgb(c), m);
    }
    pub fn box_axes_rgb(&mut self, centre: V, x: V, y: V, z: V, c: V, m: f32) {
        let (x, y, z) = (x * 0.5, y * 0.5, z * 0.5);
        for (n, r, t) in [(x, y, z), (y, z, x), (z, x, y)] {
            for dir in [n, -n] {
                let p = centre + dir;
                self.quad_rgb([p - r - t, p + r - t, p + r + t, p - r + t], dir, c, m);
            }
        }
    }
    pub fn rod(&mut self, a: V, b: V, r: f32, colour: u32, m: f32) {
        self.rod_rgb(a, b, r, V::rgb(colour), m);
    }
    pub fn rod_rgb(&mut self, a: V, b: V, r: f32, colour: V, m: f32) {
        self.taper_rgb(a, b, [r, r], 6, colour, m);
    }
    pub fn taper(&mut self, a: V, b: V, r: [f32; 2], sides: usize, c: u32, m: f32) {
        self.taper_rgb(a, b, r, sides, V::rgb(c), m);
    }
    pub fn taper_rgb(&mut self, a: V, b: V, r: [f32; 2], sides: usize, c: V, m: f32) {
        let axis = (b - a).unit();
        let cross = if axis.1.abs() > 0.93 { Z } else { Y };
        let l = axis.cross(cross).unit();
        let v = l.cross(axis);
        let circle = |i: usize| {
            let (s, t) = (TAU * (i % sides) as f32 / sides as f32).sin_cos();
            l * s + v * t
        };
        for i in 0..sides {
            let (p, q) = (circle(i), circle(i + 1));
            let (aa, ab, ba, bb) = (a + p * r[0], a + q * r[0], b + p * r[1], b + q * r[1]);
            if r[0] > 0. {
                self.tri_rgb([aa, ab, ba], p + q, c, m);
                self.tri_rgb([a, aa, ab], -axis, c, m);
            }
            if r[1] > 0. {
                self.tri_rgb([ab, bb, ba], p + q, c, m);
                self.tri_rgb([b, bb, ba], axis, c, m);
            }
        }
    }
    pub fn stone(&mut self, centre: V, size: V, sides: usize, c: u32, m: f32) {
        self.stone_rgb(centre, size, sides, V::rgb(c), m);
    }
    pub fn stone_rgb(&mut self, centre: V, size: V, sides: usize, c: V, m: f32) {
        let point = |ring: usize, i: usize| {
            let (y, r) = match ring {
                0 => (-1., 0.),
                1 => (-0.46, 0.85),
                2 => (0.15, 1.),
                3 => (0.72, 0.66),
                _ => (1., 0.),
            };
            let (s, t) = (TAU * ((i % sides) as f32 + ring as f32 * 0.26) / sides as f32).sin_cos();
            centre + V(size.0 * r * s, size.1 * y, size.2 * r * t)
        };
        for ring in 0..4 {
            for i in 0..sides {
                let (a, b, d, e) = (
                    point(ring, i),
                    point(ring, i + 1),
                    point(ring + 1, i),
                    point(ring + 1, i + 1),
                );
                if ring > 0 {
                    self.tri_rgb([a, b, d], a - centre, c, m);
                }
                if ring < 3 {
                    self.tri_rgb([b, d, e], e - centre, c, m);
                }
            }
        }
    }
}
