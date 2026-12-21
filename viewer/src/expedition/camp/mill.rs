use super::*;
use std::f32::consts::TAU;

pub fn tower(m: &mut Mesh, hub: V) {
    let base = hub - Y * 3.41 - Z * 1.23;
    let timber = 0x613027;
    let brass = 0xd78d42;
    let plaster = 0xffe7b9;
    m.taper(
        base - Y * 0.73,
        base + Y * 0.78,
        [1.56, 1.32],
        16,
        0x67626a,
        STONE,
    );
    m.taper(
        base + Y * 0.5,
        base + Y * 3.96,
        [1.31, 0.89],
        16,
        plaster,
        STONE,
    );
    for i in 0..8 {
        let a = TAU * (i as f32 + 0.5) / 8.;
        let forward = Z.offset(a);
        let side = X.offset(a);
        let p = base + forward * 1.304 + Y * 0.47;
        m.rod(p, base + forward * 0.93 + Y * 4.06, 0.062, timber, WOOD);
        m.rod(
            p + Y * 1.47 - forward * 0.18,
            base + forward.offset(0.785) * 0.91 + Y * 3.99,
            0.054,
            timber,
            WOOD,
        );
        let q = base + Z.offset(a - 0.393) * 1.03 + Y * 2.96;
        m.box_axes(q, side * 0.47, Y * 0.78, forward * 0.16, timber, WOOD);
        for k in [-1., 1.] {
            for j in [-1., 1.] {
                m.box_axes(
                    q + side * k * 0.106 + Y * j * 0.163 + forward * 0.087,
                    side * 0.159,
                    Y * 0.27,
                    forward * 0.04,
                    0xffb646,
                    18.,
                );
            }
        }
    }
    for (y, r) in [(0.6, 1.38), (1.9, 1.24), (2.21, 1.18), (3.91, 0.99)] {
        m.taper(
            base + Y * y,
            base + Y * (y + 0.13),
            [r, r],
            16,
            timber,
            WOOD,
        );
    }
    for i in 0..7 {
        let t = i as f32 / 7.;
        let r = 1.56 * (1. - t).powf(1.53);
        let p = base + Y * (3.92 + 1.77 * t);
        m.taper(
            p - Y * 0.051,
            p + Y * 0.288,
            [r, r * 0.81 - 0.008],
            16,
            if i % 2 == 0 { 0x265066 } else { 0x296875 },
            WOOD,
        );
        m.taper(
            p - Y * 0.08,
            p - Y * 0.04,
            [r * 1.01, r * 1.01],
            16,
            brass,
            GOLD,
        );
    }
    m.rod(base + Y * 5.05, base + Y * 6.52, 0.054, timber, WOOD);
    m.stone(base + Y * 5.71, V(0.16, 0.19, 0.16), 7, brass, GOLD);
    let q = base + Y * 6.37;
    m.tri(
        [q, q + X * 1.36 - Y * 0.16, q - Y * 0.46],
        Z,
        0xef4933,
        CLOTH,
    );
    m.taper(hub - Z, hub + Z * 0.18, [0.21, 0.14], 10, timber, WOOD);
    for (r, color) in [(1.54, timber), (1.43, 0xba5d34)] {
        m.taper(
            base + Y * 1.86,
            base + Y * 2.03,
            [r, r * 0.91],
            16,
            color,
            WOOD,
        );
    }
    m.block(
        base + Z * 1.24 + Y * 0.76,
        V(0.93, 1.64, 0.28),
        timber,
        WOOD,
    );
    for i in -2..3 {
        let q = base + Z * 1.397 + X * 0.149 * i as f32;
        m.block(q + Y * 0.69, V(0.137, 1.38, 0.052), 0x934535, WOOD);
    }
    for i in -1..2 {
        let q = base + Z * 1.445 + Y * (0.82 + i as f32 * 0.36);
        m.block(q, V(0.81, 0.089, 0.034), timber, WOOD);
    }
    m.light(base + Y * 1.72 + Z * 1.77, 3.6, 0xff9846, 4.3);
}

pub fn sails(m: &mut Mesh, hub: V, time: f32) {
    let centre = hub + Z * 0.21;
    for i in 0..4 {
        let (s, c) = (i as f32 * TAU * 0.25 + time * 0.39 + 0.44).sin_cos();
        let u = Y * c + X * s;
        let v = X * c - Y * s;
        m.rod(centre, centre + u * 2.72, 0.054, 0x62362a, WOOD);
        let tip = centre + u * 2.64;
        let stem = centre + u * 0.78;
        let outer = tip + v * 0.64;
        let inner = stem + v * 0.28;
        m.rod(outer, inner, 0.022, 0x62362a, WOOD);
        for j in 0..10 {
            let t = j as f32 / 10.;
            let a = stem.blend(tip, t);
            let b = inner.blend(outer, t);
            let col = if j == 1 || j >= 8 { 0xe24d32 } else { 0xffdb91 };
            m.quad(
                [
                    a,
                    b,
                    inner.blend(outer, t + 0.099),
                    stem.blend(tip, t + 0.099),
                ],
                Z,
                col,
                CLOTH,
            );
            m.rod(a + Z * 0.01, b + Z * 0.01, 0.016, 0x8f5933, WOOD);
        }
        m.rod(tip, outer, 0.022, 0x4e3228, WOOD);
    }
    m.taper(centre, centre + Z * 0.16, [0.24, 0.16], 10, 0xb46330, GOLD);
    m.stone(centre + Z * 0.19, V(0.111, 0.111, 0.093), 6, 0xffd475, GOLD);
}
