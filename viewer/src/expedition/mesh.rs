use crate::math::*;
use std::f32::consts::TAU;

pub const STONE: f32 = 0.;
pub const TURF: f32 = 1.;
pub const WATER: f32 = 2.;
pub const GLOW: f32 = 3.;
pub const PLANT: f32 = 4.;
pub const WIRE: f32 = 5.;
pub const GOLD: f32 = 6.;
pub const WOOD: f32 = 7.;
pub const CLOTH: f32 = 8.;
pub const PATH: f32 = 10.;

#[derive(Clone)]
pub struct Noise(u32);

impl Noise {
    pub fn seed(v: u32) -> Self {
        Self(v)
    }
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

#[derive(Default)]
pub struct Mesh {
    #[cfg(feature = "fir-creek")]
    pub creek: Option<std::sync::Arc<crate::creek::Site>>,
    #[cfg(feature = "fir-creek")]
    pub creek_focus: [f32; 2],
    #[cfg(feature = "fir-creek")]
    pub creek_timestamps: bool,
    #[cfg(feature = "fir-creek")]
    #[cfg(not(fir_creek_standalone))]
    pub creek_backend: crate::gpu::backend::Selection,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_native: Option<taktvale_d3d12::Validation>,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_temporal: bool,
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    pub creek_streaming: bool,
    #[cfg(not(fir_creek_standalone))]
    pub build: Option<Box<crate::stream::Build>>,
    #[cfg(not(fir_creek_standalone))]
    pub archive: Option<Box<crate::stream::Archive>>,
    pub data: Vec<u8>,
    pub forest: bool,
    #[cfg(not(fir_creek_standalone))]
    pub bed: Option<Box<crate::cover::Bed>>,
    pub plants: Vec<crate::forest::Plant>,
    pub sources: Vec<crate::particles::Source>,
    pub gusts: Vec<crate::wind::Gust>,
    #[cfg(not(fir_creek_standalone))]
    pub pages: Vec<std::sync::Arc<crate::gpu::pages::Page>>,
    #[cfg(not(fir_creek_standalone))]
    pub ahead: Vec<std::sync::Arc<crate::gpu::pages::Page>>,
    pub retained: Option<std::sync::Arc<Vec<u8>>>,
    #[cfg(not(fir_creek_standalone))]
    pub draws: Vec<crate::rig::Draw>,
    pub lights: Vec<crate::lighting::Lamp>,
    pub feet: Vec<(V, f32)>,
    pub cutaway: bool,
    pub pond: Option<f32>,
}

impl Mesh {
    pub(crate) fn offset_actors(&mut self, delta: V) {
        for v in self.data.as_chunks_mut::<40>().0 {
            for (k, x) in delta.array().into_iter().enumerate() {
                let bytes = &mut v[k * 4..k * 4 + 4];
                let p = f32::from_ne_bytes((&*bytes).try_into().unwrap());
                bytes.copy_from_slice(&(p + x).to_ne_bytes());
            }
        }
        #[cfg(not(fir_creek_standalone))]
        for draw in &mut self.draws {
            draw.translate(delta);
        }
        for source in &mut self.sources {
            source.at = source.at + delta;
        }
        for gust in &mut self.gusts {
            gust.at = gust.at + delta;
        }
        for light in &mut self.lights {
            light.at = light.at + delta;
        }
        for (at, _) in &mut self.feet {
            *at = *at + delta;
        }
    }
    pub fn light(&mut self, at: V, radius: f32, colour: u32, intensity: f32) {
        self.firelight(at, radius, colour, intensity, 0.);
    }
    pub fn firelight(&mut self, at: V, radius: f32, colour: u32, intensity: f32, spread: f32) {
        self.lights.push(crate::lighting::Lamp {
            spread,
            at,
            radius,
            tint: V::rgb(colour),
            intensity,
        });
    }
    pub fn count(&self) -> u32 {
        ((self.data.len() + self.retained.as_ref().map_or(0, |v| v.len())) / 40) as u32
    }
    pub fn vertex(&mut self, p: V, n: V, c: V, m: f32) {
        let record = [p.0, p.1, p.2, n.0, n.1, n.2, c.0, c.1, c.2, m].map(f32::to_ne_bytes);
        self.data.extend_from_slice(record.as_flattened());
    }
    pub fn sky(&mut self) {
        for p in [V(-1., -1., 0.), V(3., -1., 0.), V(-1., 3., 0.)] {
            self.vertex(p, Y, Y, 20.);
        }
    }
    pub fn tri(&mut self, points: [V; 3], out: V, colour: u32, material: f32) {
        let [a, b, c] = points;
        let mut n = (b - a).cross(c - a).unit();
        if n.dot(out) < 0. {
            n = -n;
        }
        for p in points {
            self.vertex(p, n, V::rgb(colour), material);
        }
    }
    pub fn quad(&mut self, points: [V; 4], out: V, c: u32, m: f32) {
        let [a, b, d, e] = points;
        self.tri([a, b, d], out, c, m);
        self.tri([a, d, e], out, c, m);
    }
    pub fn block(&mut self, centre: V, size: V, c: u32, m: f32) {
        self.box_axes(centre, X * size.0, Y * size.1, Z * size.2, c, m);
    }
    pub fn box_axes(&mut self, centre: V, x: V, y: V, z: V, c: u32, m: f32) {
        let (x, y, z) = (x * 0.5, y * 0.5, z * 0.5);
        for (n, r, t) in [(x, y, z), (y, z, x), (z, x, y)] {
            for dir in [n, -n] {
                let p = centre + dir;
                self.quad([p - r - t, p + r - t, p + r + t, p - r + t], dir, c, m);
            }
        }
    }
    pub fn rod(&mut self, a: V, b: V, r: f32, colour: u32, m: f32) {
        self.taper(a, b, [r, r], 6, colour, m);
    }
    pub fn taper(&mut self, a: V, b: V, r: [f32; 2], sides: usize, c: u32, m: f32) {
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
                self.tri([aa, ab, ba], p + q, c, m);
                self.tri([a, aa, ab], -axis, c, m);
            }
            if r[1] > 0. {
                self.tri([ab, bb, ba], p + q, c, m);
                self.tri([b, bb, ba], axis, c, m);
            }
        }
    }
    pub fn stone(&mut self, centre: V, size: V, sides: usize, c: u32, m: f32) {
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
                    self.tri([a, b, d], a - centre, c, m);
                }
                if ring < 3 {
                    self.tri([b, d, e], e - centre, c, m);
                }
            }
        }
    }

    pub fn halo(&mut self, p: V, a: V, b: V, r: f32, c: u32, m: f32) {
        let dir = |i: usize| {
            let (s, t) = (TAU * i as f32 / 32.).sin_cos();
            a * s + b * t
        };
        for i in 0..32 {
            let (u, v) = (dir(i), dir(i + 1));
            self.quad(
                [
                    p + u * (r - 0.019),
                    p + v * (r - 0.019),
                    p + v * (r + 0.019),
                    p + u * (r + 0.019),
                ],
                Y,
                c,
                m,
            );
        }
    }

    pub fn outline(&mut self, lo: V, hi: V, c: u32, r: f32) {
        for (u, v, w) in [
            (X * (hi.0 - lo.0), Y * (hi.1 - lo.1), Z * (hi.2 - lo.2)),
            (Y * (hi.1 - lo.1), Z * (hi.2 - lo.2), X * (hi.0 - lo.0)),
            (Z * (hi.2 - lo.2), X * (hi.0 - lo.0), Y * (hi.1 - lo.1)),
        ] {
            for a in [lo, lo + v, lo + w, lo + v + w] {
                self.rod(a, a + u, r, c, WIRE);
            }
        }
    }
}
