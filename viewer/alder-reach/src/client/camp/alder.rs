use super::*;
use crate::{gpu::Patch, grove};
use std::{collections::BTreeMap, f32::consts::TAU};

use super::places::height;
pub(super) use super::places::on;
pub use super::places::{hub, position};

const PATCH: f32 = 16.;
// `blown` in world.hlsl moves a plant by up to 0.16 m, and a banner further.
const SWAY: f32 = 0.18;

fn trail(x: f32, z: f32) -> f32 {
    let lane = (x + z * 0.32 + 1.45 * (z * 0.39).sin()).abs();
    let turn = (z - x * 0.43 + 2.51 * (x * 0.29).sin()).abs();
    let square = (x * 0.91).hypot(z * 0.75) - 0.72;
    (square.min(lane).min(turn) * 1.37 - 0.52 + 0.21 * (3.81 * x - 3.03 * z).sin()).clamp(0., 1.)
}

fn earth(m: &mut Mesh) {
    let vertex = |x: f32, z: f32| {
        let p = on(x, z);
        let n = V(
            height(x - 0.1, z) - height(x + 0.1, z),
            0.2,
            height(x, z - 0.1) - height(x, z + 0.1),
        )
        .unit();
        let c = V::rgb(0x699347).blend(
            V::rgb(0xb2b852),
            0.5 + 0.5 * (z * 0.68 + 1.7 * (x * 0.39).cos()).sin(),
        );
        let c = V::rgb(0xd4a16a).blend(c, trail(x, z));
        (p, n, c * (0.95 + 0.045 * (x * 1.45 + z * 0.83).cos()))
    };
    for i in -74..74 {
        for j in -74..74 {
            let x = i as f32;
            let z = j as f32;
            let a = vertex(x, z);
            let b = vertex(x + 1., z);
            let c = vertex(x + 1., z + 1.);
            let d = vertex(x, z + 1.);
            for (v, n, col) in [a, d, b, d, c, b] {
                m.vertex(v, n, col, TURF);
            }
        }
    }
}

fn walking_stones(m: &mut Mesh) {
    let mut r = Noise::seed(91);
    for i in -100..101 {
        let z = i as f32 * 0.53;
        let x = -z * 0.32 - 1.45 * (z * 0.39).sin();
        for side in [-1., 1.] {
            let p = on(
                x + side * r.between(0.15, 0.38),
                z + side * r.between(0.02, 0.18),
            );
            let c = r.choice(&[0xd5ad79, 0xe6bf8f, 0xb59569, 0xb99070]);
            if r.next() < 0.83 {
                m.stone(p - Y * 0.039, V(0.268, 0.061, 0.211), 5, c, STONE);
            }
        }
    }
    for _ in 0..1100 {
        let x = r.between(-8., 8.);
        let z = r.between(-8., 8.);
        let size = r.between(0.013, 0.047);
        if trail(x, z) > 0.93 || x * x + z * z < 0.2 {
            continue;
        }
        let p = on(x, z);
        let d = X.offset(r.next() * TAU);
        m.tri(
            [
                p + Y * 0.006 - d * size,
                p + Y * 0.008 + d.cross(Y) * size,
                p + Y * 0.005 + d * size,
            ],
            Y,
            r.choice(&[0xc59760, 0xf3d199, 0xb69155, 0xe5bc8b]),
            STONE,
        );
    }
}

fn meadow(m: &mut Mesh, lean: bool) {
    for i in -8..8 {
        for j in -8..8 {
            let near = (-2..2).contains(&i) && (-2..2).contains(&j);
            let seed = 101 + (i + 8) * 16 + j + 8;
            let mut r = Noise::seed(seed as u32);
            let count = if lean { 13 } else { 39 } * if near { 3 } else { 1 };
            for n in 0..count {
                let x = (i as f32 + r.next()) * 8.;
                let z = (j as f32 + r.next()) * 8.;
                let p = on(x, z);
                let size = if near {
                    r.between(0.45, 0.94)
                } else {
                    r.between(0.66, 1.51)
                };
                if n == 0 {
                    m.stone(p - Y * 0.035, V(0.087, 0.057, 0.119), 4, 0x968f67, STONE);
                }
                if trail(x, z) < 0.54 || x * x + z * z < 3.8 {
                    continue;
                }
                let flower = (x * 0.91 + z * 0.72).sin() > 0.17 && r.next() < 0.4;
                if flower {
                    grove::wildflower(m, p, &mut r, size * 0.79);
                }
                grove::tuft(m, p - Y * 0.025, &mut r, size);
            }
        }
    }
    let mut r = Noise::seed(2361);
    for i in 0..58 {
        let angle = i as f32 * 2.4;
        let d = Z.offset(angle);
        let q = d * r.between(1.84, 7.43);
        if trail(q.0, q.2) < 0.6 {
            continue;
        }
        let p = on(q.0, q.2);
        for _ in 0..6 {
            let off = X * r.between(-0.45, 0.45) + Z * r.between(-0.29, 0.29);
            let size = r.between(0.4, 0.86);
            grove::wildflower(m, p + off, &mut r, size);
        }
    }
}

fn wood(m: &mut Mesh, lean: bool) {
    let mut r = Noise::seed(40);
    for i in 0..290 {
        let dir = Z.offset(i as f32 * 2.39996);
        let dist = if i < 30 {
            r.between(8., 16.)
        } else {
            r.between(19., 75.)
        };
        let p = dir * dist;
        if p.0.abs().max(p.2.abs()) > 65.
            || trail(p.0, p.2) < 0.63
            || p.0.hypot(p.2) < 7.
            || (p - V(-5., 0., -8.)).length() < 3.5
        {
            continue;
        }
        let at = on(p.0, p.2) - Y * 0.19;
        let h = r.between(3.1, 7.4);
        if i % 5 == 2 || i % 7 == 0 {
            grove::maple(m, at, &mut r, h * 0.83, lean)
        } else {
            grove::pine(m, at, h, lean);
        }
        if i < 62 {
            let q = at + X * r.between(-1., 1.) + Z * r.between(-0.3, 0.29);
            m.stone(q, V(0.69, 0.56, 0.81), 7, 0x6a776d, STONE);
            m.stone(q + Y * 0.28, V(0.67, 0.38, 0.69), 7, 0x809844, TURF);
        }
    }
    for (x, z, h) in [
        (-5.25, 1.2, 5.62),
        (4.34, -3.9, 4.12),
        (-7.26, -4.53, 4.56),
        (6.7, 3.6, 6.62),
    ] {
        let p = on(x, z);
        grove::maple(m, p, &mut r, h, lean);
        grove::border(m, p + X * 0.83, &mut r);
        grove::border(m, p - X * 0.72, &mut r);
    }
}

fn scenery(m: &mut Mesh, lean: bool) {
    earth(m);
    walking_stones(m);
    meadow(m, lean);
    wood(m, lean);
    super::mill::tower(m, hub());
}

fn backdrop(m: &mut Mesh, lean: bool) {
    m.sky();
    m.block(V(0., -4.68, 0.), V(480., 0.18, 480.), 0x258994, WATER);
    crate::mountains(m, V::default(), lean);
}

fn place(vertex: &[u8]) -> V {
    let [x, y, z] = std::array::from_fn(|i| f32::from_ne_bytes(vertex.as_chunks::<4>().0[i]));
    V(x, y, z)
}

fn patch(data: Vec<u8>) -> Patch {
    let points = || data.as_chunks::<40>().0.iter().map(|v| place(v));
    let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in points() {
        for (i, v) in p.array().into_iter().enumerate() {
            (low[i], high[i]) = (low[i].min(v), high[i].max(v))
        }
    }
    let [x, y, z] = std::array::from_fn(|i| (low[i] + high[i]) * 0.5);
    let centre = V(x, y, z);
    let reach = points().map(|p| (p - centre).length()).fold(0., f32::max);
    Patch {
        centre,
        radius: reach + SWAY,
        data,
    }
}

fn patches(data: &[u8]) -> Vec<Patch> {
    let mut cells = BTreeMap::<[i32; 2], Vec<u8>>::new();
    for triangle in data.as_chunks::<120>().0 {
        let [a, b, c] = [0, 40, 80].map(|i| place(&triangle[i..]));
        let middle = (a + b + c) * (1. / 3.);
        let cell = [middle.0, middle.2].map(|v| (v / PATCH).floor() as i32);
        cells.entry(cell).or_default().extend_from_slice(triangle)
    }
    cells.into_values().map(patch).collect()
}

pub fn build(lean: bool) -> Land {
    let (mut mesh, mut near) = (Mesh::default(), Mesh::default());
    backdrop(&mut mesh, lean);
    scenery(&mut near, lean);
    mesh.lights.extend(near.lights);
    Land {
        mesh,
        patches: patches(&near.data),
        ..Land::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted<'a>(parts: impl Iterator<Item = &'a [u8]>) -> Vec<&'a [u8; 120]> {
        let mut triangles: Vec<_> = parts.flat_map(|p| p.as_chunks::<120>().0).collect();
        triangles.sort_unstable();
        triangles
    }

    #[test]
    fn the_patches_and_the_mesh_around_them_keep_every_triangle_and_lamp_once() {
        let land = build(true);
        let mut whole = Mesh::default();
        backdrop(&mut whole, true);
        scenery(&mut whole, true);
        let patches = land.patches.iter().map(|p| &p.data[..]);
        let split = sorted(patches.chain([&land.mesh.data[..]]));
        assert!(split == sorted([&whole.data[..]].into_iter()));
        assert_eq!(land.mesh.lights.len(), whole.lights.len());
    }

    #[test]
    fn a_patch_and_the_sway_of_its_plants_stay_inside_its_sphere() {
        let first_banner = 32.;
        for patch in build(false).patches {
            assert!(patch.radius < 2. * PATCH);
            for v in patch.data.as_chunks::<40>().0 {
                let [x, y, z, material] =
                    [0, 4, 8, 36].map(|i| f32::from_ne_bytes([v[i], v[i + 1], v[i + 2], v[i + 3]]));
                assert!((V(x, y, z) - patch.centre).length() + SWAY <= patch.radius);
                assert!(material < first_banner);
            }
        }
    }
}
