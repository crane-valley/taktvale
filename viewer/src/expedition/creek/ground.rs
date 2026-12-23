use super::scene::Scene;
use crate::math::{V, X};

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn hash(mut u: u32) -> u32 {
    u = (u ^ (u >> 16)).wrapping_mul(0x7feb352d);
    u = (u ^ (u >> 15)).wrapping_mul(0x846ca68b);
    u ^ (u >> 16)
}
pub fn noise(x: f32, z: f32) -> f32 {
    let value = |a: i32, b: i32| {
        (hash((a as u32).wrapping_mul(1973) ^ (b as u32).wrapping_mul(9277)) >> 8) as f32
            / 16777216.
    };
    let (i, j) = (x.floor() as i32, z.floor() as i32);
    let (s, t) = (smooth(0., 1., x - i as f32), smooth(0., 1., z - j as f32));
    let row = |k| value(i, k) * (1. - s) + value(i + 1, k) * s;
    row(j) * (1. - t) + row(j + 1) * t
}
pub fn centre(z: f32) -> f32 {
    let bend = smooth(8., 21., z.abs());
    -2.15
        + 7.3 * bend * (z * 0.108).sin()
        + 0.77 * (z * 0.32 - 0.4).sin()
        + 0.52 * (z * 0.16 + 1.15).sin()
        + 0.19 * (z * 0.88 + 0.3).sin()
}
pub fn path(z: f32) -> f32 {
    2.84 + 0.36 * (z * 0.62 - 1.).sin() + 0.45 * (z * 0.3 + 0.6).cos()
}

#[derive(Clone, Copy)]
pub struct Ground {
    width: f32,
    camp: [f32; 2],
    seed: f32,
}
impl Ground {
    pub fn new(scene: &Scene) -> Self {
        Self {
            width: scene.creek.width,
            camp: scene.camp.position,
            seed: (hash(scene.seed) % 65536) as f32 * 0.02,
        }
    }
    pub fn bank(self, x: f32, z: f32) -> f32 {
        (x - centre(z)).abs()
            - self.width * (1. + 0.19 * (z * 0.63 + 0.7).sin() + 0.12 * (z * 1.31 - 0.4).sin())
            + 0.24 * (noise(x * 1.4, z * 1.4) - 0.5)
    }
    pub fn clearing(self, x: f32, z: f32) -> f32 {
        ((x - self.camp[0]).powi(2) + (z - self.camp[1]).powi(2)).sqrt()
    }
    pub fn trail(self, x: f32, z: f32) -> f32 {
        let distance = (x - path(z)).abs();
        let track = 1.
            - smooth(
                0.29,
                1.05,
                distance + 0.34 * (noise(x * 1.3, z * 1.3) - 0.5),
            );
        let open = 1. - smooth(1.3, 3.7, self.clearing(x, z) + noise(x, z) * 0.46);
        open.max(track * smooth(-5., 0., z))
    }
    pub fn height(self, x: f32, z: f32) -> f32 {
        let bank = self.bank(x, z);
        let land = smooth(-1.19, 1.4, bank);
        let mid = noise(x * 0.32 + self.seed, z * 0.32);
        let rough = noise(x * 0.93 + 17.3, z * 0.93) - 0.5;
        let fine = noise(x * 3.1, z * 3.1) - 0.5;
        let radius = (x * x + z * z).sqrt();
        let hill = (radius - 9.).max(0.) * (0.045 + 0.14 * noise(x * 0.052 + 7.8, z * 0.052))
            + smooth(5., 23., radius) * 4.3 * noise(x * 0.077, z * 0.077 - 22.);
        let bump = 0.62 * (mid - 0.46) + 0.29 * rough;
        let dry =
            0.52 + (bump + 0.09 * (0.67 * x + 0.37 * z).sin()) * (1. - 0.81 * self.trail(x, z));
        let descent = smooth(0.52, 12.3, bank);
        let ridge = hill * descent;
        let floor = 0.48 + (dry + ridge - 0.48) * smooth(3.3, 5.7, self.clearing(x, z));
        let wet = -0.29 + 0.125 * rough + 0.055 * mid;
        let micro = fine * (0.071 - 0.044 * self.trail(x, z));
        smooth(13., 28., z.abs()) * 1.77
            + wet
            + (floor.max(0.07) - wet) * land
            + micro
            + 0.018 * (noise(x * 7.5, z * 7.5) - 0.5)
    }
    pub fn point(self, x: f32, z: f32) -> V {
        V(x, self.height(x, z), z)
    }
    pub fn normal(self, x: f32, z: f32, r: f32) -> V {
        V(
            self.height(x - r, z) - self.height(x + r, z),
            2. * r,
            self.height(x, z - r) - self.height(x, z + r),
        )
        .unit()
    }
    pub fn relief(self, x: f32, z: f32) -> [f32; 3] {
        let moss =
            (noise(x * 0.44 - 3.6, z * 0.44) * 0.7 + noise(x * 1.35, z * 1.35) * 0.3).clamp(0., 1.);
        [self.trail(x, z), moss, smooth(-0.25, 0.81, self.bank(x, z))]
    }
}

pub(super) fn span(lean: bool) -> u32 {
    if lean { 284 } else { 424 }
}

pub(super) fn axis(t: f32) -> f32 {
    let q = 2. * t - 1.;
    q * 19. + 75. * q.powi(7)
}

#[derive(Default)]
pub struct Geometry {
    pub bytes: Vec<u8>,
    pub indices: Vec<u32>,
}
impl Geometry {
    pub fn vertex(&mut self, p: V, n: V, t: V, uv: [f32; 2], extra: [f32; 3]) {
        for f in p.array() {
            self.bytes.extend(f.to_le_bytes());
        }
        for v in [n, t] {
            self.bytes
                .extend(v.array().map(|c| (c * 127.).round() as i8 as u8));
            self.bytes.push(129);
        }
        for f in uv {
            self.bytes.extend(f.to_le_bytes());
        }
        for f in extra.into_iter().chain([0.]) {
            self.bytes
                .extend(((f * 32767.).round() as i16).to_le_bytes());
        }
    }
    pub fn grid(&mut self, nx: u32, ny: u32, mut emit: impl FnMut(&mut Self, f32, f32)) {
        let base = (self.bytes.len() / crate::forest_pack::STRIDE) as u32;
        for j in 0..=ny {
            for i in 0..=nx {
                emit(self, i as f32 / nx as f32, j as f32 / ny as f32);
                if i < nx && j < ny {
                    let a = base + j * (nx + 1) + i;
                    let b = a + nx + 1;
                    self.indices.extend([a, b, a + 1, b, b + 1, a + 1]);
                }
            }
        }
    }
    pub fn terrain(g: Ground, lean: bool) -> Self {
        let mut geo = Self::default();
        let n = span(lean);
        geo.grid(n, n, |o, u, v| {
            let (x, z) = (axis(u), axis(v));
            let p = g.point(x, z);
            let n = g.normal(x, z, 0.08);
            let t = (X - n * n.0).unit();
            o.vertex(p, n, t, [x, z], g.relief(x, z));
        });
        geo
    }
}
