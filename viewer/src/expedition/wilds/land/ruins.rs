use super::*;
use std::f32::consts::{PI, TAU};

const BRONZE: u32 = 0xa36437;
const FASCIA: u32 = 0x265758;

fn lantern(m: &mut Mesh, at: V, size: f32) {
    let up = Y * size;
    m.taper(
        at - up * 0.48,
        at + up * 0.33,
        [0.245 * size, 0.30 * size],
        8,
        0xffcb6c,
        18.,
    );
    for t in [-0.45, 0.32] {
        m.taper(
            at + up * t,
            at + up * (t + 0.09),
            [0.32 * size; 2],
            8,
            BRONZE,
            GOLD,
        );
    }
    for i in 0..4 {
        let d = Z.offset(i as f32 * PI * 0.5);
        m.taper(
            at + up * 0.35 + d * size * 0.299,
            at - up * 0.47 + d * size * 0.25,
            [0.028 * size; 2],
            4,
            0x4b3533,
            WOOD,
        );
    }
    m.taper(
        at + up * 0.37,
        at + up * 0.79,
        [0.49 * size, 0.028],
        8,
        FASCIA,
        16.,
    );
    m.firelight(at, 5.3 * size, 0xffac58, 1.92, 0.15);
}

pub(super) fn marker(m: &mut Mesh, p: V, h: f32) {
    m.taper(p - Y * 0.26, p + Y * 0.59, [0.47, 0.29], 7, 0x9f8d76, 14.);
    m.taper(p + Y * 0.47, p + Y * h, [0.125, 0.077], 8, 0x6a4128, WOOD);
    m.rod(
        p + Y * (h - 0.22) - Z * 0.35,
        p + Y * (h - 0.22) + Z * 0.68,
        0.075,
        0x5b3022,
        WOOD,
    );
    for y in [0.48, 0.61, h - 0.51, h - 0.35, h - 0.11] {
        m.taper(p + Y * y, p + Y * (y + 0.064), [0.14; 2], 8, 0xdd9f48, GOLD);
    }
    m.rod(
        p + Y * (h - 0.24) + Z * 0.53,
        p + Y * (h - 0.68) + Z * 0.53,
        0.017,
        BRONZE,
        GOLD,
    );
    lantern(m, p + Y * (h - 0.78) + Z * 0.53, 0.62);
    m.taper(p + Y * h, p + Y * (h + 0.45), [0.16, 0.], 7, 0xf8b447, GOLD);
    let a = p + Y * (h - 0.29) - Z * 0.25;
    for i in 0..8 {
        let v = |n: usize, s: f32| {
            let t = n as f32 * 0.125;
            a + X * (t * 0.58 + (t * 6.8).sin() * 0.11) + V(0., -1.43 * t - s * 0.21, s * 0.41)
        };
        m.quad(
            [v(i, -0.5), v(i, 0.5), v(i + 1, 0.5), v(i + 1, -0.5)],
            X,
            if i == 1 || i == 6 { 0xffd36e } else { 0xb73e31 },
            11.,
        );
    }
}
fn arch(m: &mut Mesh, base: V) {
    let mut rng = Noise::seed(30598);
    for sign in [-1., 1.] {
        let p = base + X * (sign * 4.65);
        for row in 0..10 {
            let y = row as f32 * 0.83 - 3.92;
            let r = if row == 0 || row == 9 { 2.81 } else { 2.2 };
            let colour = rng.choice(&[0xb9a587, 0xbcb099, 0xab9475, 0xcfc4a9]);
            m.block(p + Y * y, V(r, 0.836, r * 1.12), colour, 14.);
            if row == 5 || row == 8 || row == 9 {
                m.block(
                    p + Y * (y - 0.28),
                    V(r * 1.09, 0.108, r * 1.24),
                    0x785946,
                    14.,
                );
                m.block(
                    p + Y * (y - 0.21),
                    V(r * 1.11, 0.057, r * 1.27),
                    0xdfad58,
                    GOLD,
                );
            }
        }
        for z in [-1., 1.] {
            let b = p + Z * z * 1.34;
            m.taper(b - Y * 1.6, b + Y * 3.7, [0.63, 0.49], 9, 0xa7997b, 14.);
            m.taper(b + Y * 3.25, b + Y * 3.67, [0.65; 2], 9, 0xbd813d, GOLD);
            for y in [0.31, 0.57, 2.93, 3.11] {
                m.taper(b + Y * y, b + Y * (y + 0.107), [0.603; 2], 10, BRONZE, GOLD);
            }
            let plaque = b + Y * 1.77 + Z * z * 0.54;
            m.box_axes(
                plaque,
                (X + Y) * 0.53,
                (X - Y) * 0.53,
                Z * 0.113,
                BRONZE,
                GOLD,
            );
            m.box_axes(
                plaque + Z * z * 0.067,
                (X + Y) * 0.385,
                (X - Y) * 0.385,
                Z * 0.071,
                FASCIA,
                16.,
            );
            m.box_axes(
                plaque + Z * z * 0.121,
                (X + Y) * 0.22,
                (X - Y) * 0.22,
                Z * 0.059,
                0xffcb61,
                18.,
            );
        }
    }
    for i in 0..23 {
        let a = PI * i as f32 / 23.;
        let b = PI * (i + 1) as f32 / 23.;
        let d = |t: f32| X * t.cos() + Y * t.sin();
        let centre = base + Y * 3.72;
        let r = if i == 11 { 6.27 } else { 5.83 };
        let tile = [
            centre + d(a) * 3.62,
            centre + d(a) * r,
            centre + d(b) * r,
            centre + d(b) * 3.62,
        ];
        let depth = if i == 11 { 1.82 } else { 1.43 };
        let c = rng.choice(&[0xb19e81, 0xc4ad8a, 0xa3957a, 0xc0a789]);
        for s in [-1., 1.] {
            m.quad(tile.map(|v| v + Z * (s * depth)), Z * s, c, 14.);
            m.rod(
                centre + d(a) * 4.14 + Z * s * depth,
                centre + d(b) * 4.14 + Z * s * depth,
                0.091,
                BRONZE,
                GOLD,
            );
        }
        for j in 0..4 {
            let p = tile[j];
            let q = tile[(j + 1) % 4];
            m.quad(
                [p - Z * depth, p + Z * depth, q + Z * depth, q - Z * depth],
                (p + q) * 0.5 - centre,
                c,
                14.,
            );
        }
        let moss = tile[1] + Z * 1.23;
        for sign in [-1., 1.] {
            let p = centre + d((a + b) * 0.5) * 5.61 + Z * sign * 1.44;
            m.rod(
                centre + d(a) * 5.54 + Z * sign * 1.45,
                centre + d(b) * 5.54 + Z * sign * 1.45,
                0.054,
                BRONZE,
                GOLD,
            );
            let mut pos = p;
            let leaves = if i % 4 == 1 { 14 } else { 4 };
            for _ in 0..leaves {
                pos = pos + X * rng.between(-0.09, 0.09) - Y * rng.between(0.06, 0.19)
                    + Z * sign * 0.014;
                for u in [-1., 1.] {
                    let ray = X * u * rng.between(0.056, 0.23) - Y * rng.between(0.06, 0.29)
                        + Z * sign * 0.018;
                    crate::grove::spray(
                        m,
                        pos,
                        ray,
                        ray.cross(Z) * 0.32,
                        V::rgb(0x3a7045),
                        V::rgb(0xbec850),
                        11.,
                    );
                }
            }
        }
        for _ in 0..7 {
            let p = moss + Z * rng.between(-1.88, 0.26) + X * rng.between(-0.42, 0.44);
            let d = Z.offset(rng.next() * TAU) * 0.52;
            m.tri([p - d, p + d, p + Y * 0.38 + Z * 0.32], Y, 0x7e9643, 4.);
        }
    }
    let pivot = base + Y * 5.74;
    m.rod(pivot, pivot + Y * 1.85, 0.046, BRONZE, GOLD);
    for r in [1.21, 1.45] {
        m.halo(pivot, X, Y, r, 0xe4b666, 16.);
    }
    for i in 0..8 {
        let a = X * (TAU * i as f32 / 8.).cos() + Y * (TAU * i as f32 / 8.).sin();
        m.taper(
            pivot + a * 1.16,
            pivot + a * 1.71,
            [0.105, 0.],
            5,
            0xffcd76,
            16.,
        );
    }
    lantern(m, pivot, 1.22);
}

pub(super) fn build(m: &mut Mesh, c: Chart, x: i32, z: i32) {
    let [i, j] = [x + c.origin[0], z + c.origin[1]];
    if j.rem_euclid(192) == 0 && i.rem_euclid(192) == 0 {
        arch(m, V(x as f32 + 23., 0.55, z as f32 + 3.));
    }
    if j.rem_euclid(192) == 0 && i.rem_euclid(64) == 0 {
        let a = x + 6;
        let v = (z + 5..z + 23)
            .min_by(|&u, &v| c.site(a, u).trail.total_cmp(&c.site(a, v).trail))
            .unwrap()
            - 2;
        marker(m, V(a as f32, c.site(a, v).y, v as f32), 3.04);
    }
}
