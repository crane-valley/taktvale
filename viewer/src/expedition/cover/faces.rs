use super::Recipe;
use crate::{gpu::pages::Page, math::V, mesh::TURF};
use std::sync::Arc;

// Two terrain triangles per cell precede the water sheet and static geometry.
pub struct Bed {
    pub origin: [i32; 2],
    corner: [i32; 2],
    pub soil: [[u8; 2]; 1024],
}
impl Bed {
    pub fn new(origin: [i32; 2], corner: [i32; 2]) -> Box<Self> {
        Box::new(Self {
            origin,
            corner,
            soil: [[0; 2]; 1024],
        })
    }
}

pub const FACE: usize = 48;
pub const LIMIT: usize = 8192;
pub fn centre(focus: V) -> [i32; 2] {
    [focus.0, focus.2].map(|v| (v / 4.).round() as i32 * 4)
}

fn number(data: &[u8], i: usize) -> f32 {
    f32::from_ne_bytes(data[i..i + 4].try_into().unwrap())
}
fn vector(data: &[u8], i: usize) -> V {
    V(number(data, i), number(data, i + 4), number(data, i + 8))
}

fn seed(p: V, origin: [i32; 2]) -> u32 {
    let x = (p.0 * 64.).round() as i32;
    let z = (p.2 * 64.).round() as i32;
    let y = (p.1 * 64.).round() as i32;
    (x.wrapping_add(origin[0].wrapping_mul(64)) as u32).wrapping_mul(0x4f353df1)
        ^ (z.wrapping_add(origin[1].wrapping_mul(64)) as u32).wrapping_mul(0xa3b19535)
        ^ (y as u32).wrapping_mul(0x9e3779b9)
}

#[derive(Default)]
pub struct Faces {
    pub data: Vec<[u8; FACE]>,
    pub origin: [i32; 2],
    pub rocks: usize,
    pub omitted: usize,
}
impl Faces {
    fn add(&mut self, mut tri: [V; 3], normal: V, soil: [u8; 2], rock: bool, density: f32) {
        let [a, b, c] = tri;
        let n = (b - a).cross(c - a);
        let area = n.length() * 0.5;
        if area < 1e-7 || density <= 0. || soil[0] == 0 {
            return;
        }
        if n.dot(normal) < 0. {
            tri.swap(1, 2);
        }
        let blocks = (area * density / 16.).ceil() as usize;
        let used = blocks.min(64).min(LIMIT - self.data.len());
        self.omitted += blocks - used;
        if used == 0 {
            return;
        }
        let key = seed((a + b + c) * (1. / 3.), self.origin);
        let mask = u16::from_le_bytes(soil) as u32;
        let mut bytes = [0u8; FACE];
        for (i, p) in tri.into_iter().enumerate() {
            bytes[i * 16..i * 16 + 12]
                .copy_from_slice(p.array().map(f32::to_ne_bytes).as_flattened());
        }
        bytes[12..16].copy_from_slice(&key.to_ne_bytes());
        bytes[28..32].copy_from_slice(&mask.to_ne_bytes());
        for block in 0..used {
            let flags = (block as u32 * 2) | u32::from(rock);
            bytes[44..].copy_from_slice(&flags.to_ne_bytes());
            self.data.push(bytes);
        }
        self.rocks += used * usize::from(rock);
    }
    pub fn gather(&mut self, pages: &[Arc<Page>], at: [i32; 2], r: &Recipe, lean: bool) {
        self.data.clear();
        self.rocks = 0;
        self.omitted = 0;
        let radius = if lean { 10 } else { 16 };
        let factor = if lean { 0.46 } else { 1. };
        let [ground, mesh] = [false, true].map(|rock| r.rate(rock) * factor);
        let gap = |a: i32, b: i32| (a - b).abs();
        for page in pages {
            let Some(bed) = &page.bed else { continue };
            let [x, z] = bed.corner;
            if gap(at[0], x + 16) > radius + 28 || gap(at[1], z + 16) > radius + 28 {
                continue;
            }
            self.origin = bed.origin;
            for (i, face) in page.data.as_chunks::<120>().0.iter().enumerate() {
                let k = number(face, 36);
                let rock = k == 14.;
                let soil = if rock {
                    if mesh == 0. {
                        continue;
                    }
                    let local = |i: usize| {
                        ((number(face, i) + number(face, i + 40) + number(face, i + 80)) / 3.)
                            .floor() as i32
                    };
                    let tile = |v: i32, corner: i32| (v - corner).clamp(0, 31) as usize;
                    let damp = bed.soil[tile(local(8), z) * 32 + tile(local(0), x)][1];
                    [255, damp.max(84)]
                } else if i < 2048 && k == TURF {
                    if ground == 0. {
                        continue;
                    }
                    let s = bed.soil[i / 2];
                    if s[0] == 0 {
                        continue;
                    }
                    s
                } else {
                    continue;
                };
                let tri = [0, 40, 80].map(|idx| vector(face, idx));
                if tri.iter().all(|p| p.1 <= 0.) {
                    continue;
                }
                let axis = |v: [f32; 3], a: i32| {
                    let d = v.map(|p| p - a as f32);
                    let min = d.into_iter().fold(f32::INFINITY, f32::min);
                    let max = d.into_iter().fold(f32::NEG_INFINITY, f32::max);
                    min.max(-max).max(0.)
                };
                let dx = axis(tri.map(|p| p.0), at[0]);
                let dz = axis(tri.map(|p| p.2), at[1]);
                if dx * dx + dz * dz > (radius * radius) as f32 {
                    continue;
                }
                self.add(
                    tri,
                    vector(face, 12),
                    soil,
                    rock,
                    if rock { mesh } else { ground },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{X, Y, Z};
    #[test]
    fn negative_origins_use_the_same_face_key() {
        let a = V(-3.45, 1.1, 2.5);
        assert_eq!(seed(a, [0, 0]), seed(a + X * 64. - Z * 128., [-64, 128]));
        assert_ne!(seed(a, [0, 0]), seed(a + Y, [0, 0]));
        assert_eq!(centre(V(-2.1, 0., 2.1)), [-4, 4]);
    }
    #[test]
    fn masks_winding_and_both_work_limits() {
        let mut f = Faces::default();
        let t = [Y, Y + X, Y + Z];
        f.add(t, Y, [0, 255], false, 12.);
        f.add([Y; 3], Y, [255; 2], true, 12.);
        assert!(f.data.is_empty());
        f.add(t, Y, [255; 2], true, 72.);
        assert_eq!(f.rocks, 3);
        assert_eq!(vector(&f.data[0], 16).2, 1.);
        for _ in 0..200 {
            f.add([Y, Y + X * 16., Y + Z * 16.], Y, [255; 2], true, 160.);
        }
        assert_eq!(f.data.len(), LIMIT);
        assert_eq!(f.omitted, 200 * 1280 + 3 - LIMIT);
    }
}
