//! Grow two sprays of each species in a small two-channel texture array.
//! The same masks cover sun, colour and reflection samples.
use super::V;
use crate::mesh::Noise;
pub const SIDE: usize = 256;
pub const LAYERS: usize = 4;
pub const LEVELS: u32 = SIDE.ilog2() + 1;
pub const BYTES: usize = (SIDE * SIDE * 4 - 1) / 3 * LAYERS * 2;
const SCALE: usize = 2;
const N: usize = SIDE * SCALE;
const TWIG: u8 = 91;

struct Sheet(Vec<u8>);
fn wedge(a: V, b: V) -> f32 {
    a.0 * b.1 - a.1 * b.0
}
fn point(x: f32, y: f32) -> V {
    V(x, y, 0.)
}
impl Sheet {
    fn triangle(&mut self, a: V, b: V, c: V, tint: u8) {
        let [a, b, c] = [a, b, c].map(|p| p * N as f32);
        let u = b - a;
        let v = c - a;
        let area = wedge(u, v);
        if area.abs() < 1e-6 {
            return;
        }
        let range = |a: f32, b: f32, c: f32| {
            a.min(b).min(c).floor() as usize..(a.max(b).max(c).ceil() as usize).min(N)
        };
        for j in range(a.1, b.1, c.1) {
            for i in range(a.0, b.0, c.0) {
                let q = point(i as f32 + 0.5, j as f32 + 0.5) - a;
                let x = wedge(q, v) / area;
                let y = wedge(u, q) / area;
                if x >= 0. && y >= 0. && x + y <= 1. {
                    self.0[j * N + i] = tint;
                }
            }
        }
    }
    fn line(&mut self, a: V, b: V, width: f32, tint: u8) {
        let d = (b - a).unit();
        let w = point(-d.1, d.0) * width;
        self.triangle(a - w, a + w, b + w * 0.39, tint);
        self.triangle(a - w, b + w * 0.39, b - w * 0.39, tint);
    }
    fn fir(&mut self, rng: &mut Noise) {
        let axis = |t: f32| point(0.5 + (t * 6.).sin() * 0.024, t);
        for i in 0..13 {
            let t = i as f32 / 13.;
            let a = axis(0.03 + t * 0.83);
            let b = axis(0.03 + (t + 1. / 13.) * 0.83);
            self.line(a, b, 0.017 - 0.011 * t, TWIG);
            for sign in [-1., 1.] {
                let stem = a.blend(b, rng.between(0., 0.97));
                let delta = point(
                    sign * rng.between(0.27, 0.42) * (1. - 0.73 * t),
                    rng.between(0.15, 0.27) * (1. - 0.42 * t),
                );
                let normal = point(-delta.1, delta.0).unit();
                self.line(stem, stem + delta, 0.008, TWIG);
                for j in 0..15 {
                    let u = j as f32 / 15.;
                    let at = stem + delta * u;
                    let tint = rng.between(99., 166.) + 51. * u + 18. * t;
                    for side in [-1., 1.] {
                        let tip = at
                            + delta * rng.between(0.16, 0.31)
                            + normal * (side * rng.between(0.036, 0.082) * (1. - 0.58 * u));
                        self.line(
                            at,
                            tip,
                            rng.between(0.004, 0.012),
                            (tint + side * 16.) as u8,
                        );
                    }
                }
            }
        }
    }
    fn maple(&mut self, rng: &mut Noise) {
        let root = point(0.5, 0.01);
        self.line(root, point(0.5, 0.87), 0.014, TWIG);
        for i in 0..6 {
            let t = i as f32 / 6.;
            for sign in [-1., 1.] {
                let base = point(0.5, 0.059 + 0.82 * t + rng.between(-0.025, 0.033));
                let stem = point(
                    sign * rng.between(0.25, 0.36) * (1. - 0.51 * t),
                    rng.between(0.11, 0.21) * (1. - 0.33 * t),
                );
                self.line(base, base + stem, 0.008, TWIG);
                for j in 0..4 {
                    let a = base + stem * (0.19 + j as f32 * 0.236);
                    let phi =
                        sign * (rng.between(0.63, 1.23) + if j % 2 == 0 { -0.70 } else { 0.78 });
                    let (x, y) = phi.sin_cos();
                    let length = rng.between(0.108, 0.186) * (1. - 0.16 * t);
                    let d = point(x, y) * length;
                    let wide = point(y, -x) * length;
                    let centre = a + d * 0.43;
                    let tint = rng.between(105., 180.) + t * 44.;
                    for half in [-1., 1.] {
                        let mut prev = a;
                        for (k, (u, v)) in [
                            (0.4, 0.18),
                            (0.32, 0.28),
                            (0.67, 0.47),
                            (0.31, 0.46),
                            (0.44, 0.81),
                            (0.15, 0.64),
                            (0., 1.),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let next = a + d * v + wide * (u * half);
                            self.triangle(
                                centre,
                                prev,
                                next,
                                (tint + half * 11. + k as f32 * 3.) as u8,
                            );
                            prev = next;
                        }
                    }
                    self.line(a, a + d * 0.87, 0.0021, (tint + 36.) as u8);
                }
            }
        }
    }
    fn resolve(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SIDE * SIDE * 2);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let i = (y * N + x) * 2;
                let values = [self.0[i], self.0[i + 1], self.0[i + N], self.0[i + N + 1]];
                let n = values.iter().filter(|v| **v != 0).count();
                let sum = values.into_iter().map(usize::from).sum::<usize>();
                out.extend([sum.checked_div(n).unwrap_or(152) as u8, (n * 255 / 4) as u8]);
            }
        }
        out
    }
}

pub fn atlas() -> Vec<u8> {
    let mut data = Vec::with_capacity(BYTES);
    for layer in 0..LAYERS {
        let mut sheet = Sheet(vec![0; N * N]);
        let mut rng = Noise::seed(3117 + layer as u32 * 721);
        if layer < 2 {
            sheet.fir(&mut rng)
        } else {
            sheet.maple(&mut rng)
        }
        let mut level = sheet.resolve();
        data.extend_from_slice(&level);
        for mip in 1..LEVELS {
            let side = SIDE >> mip;
            let mut next = Vec::with_capacity(side * side * 2);
            for y in 0..side {
                for x in 0..side {
                    let i = 4 * (y * side * 2 + x);
                    let mut brightness = 0;
                    let mut coverage = 0;
                    for d in [0, 2, side * 4, side * 4 + 2] {
                        let a = usize::from(level[i + d + 1]);
                        brightness += usize::from(level[i + d]) * a;
                        coverage += a;
                    }
                    let value = brightness.checked_div(coverage).unwrap_or(152);
                    next.extend([value as u8, (coverage * 29 / 100).min(255) as u8]);
                }
            }
            level = next;
            data.extend_from_slice(&level);
        }
    }
    assert_eq!(data.len(), BYTES);
    data
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_have_both_holes_and_detail_at_multiple_distances() {
        let a = atlas();
        assert_eq!(a, atlas());
        assert_eq!(a.len(), 699048);
        for layer in a.as_chunks::<{ BYTES / LAYERS }>().0 {
            let mut pixels = layer.as_slice();
            for mip in 0..=4 {
                let count = (SIDE >> mip).pow(2);
                let used = pixels[..count * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|p| p[1] > 100)
                    .count();
                assert!(
                    used > count / 9 && used < count * 9 / 10,
                    "mip {mip} coverage {used}/{count}"
                );
                pixels = &pixels[count * 2..];
            }
        }
    }
}
