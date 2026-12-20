use crate::{math::*, mesh::*};
use std::f32::consts::TAU;
use taktvale_action::{
    room3::{Room, SAMPLE},
    space3::{Point, REGION},
};

pub struct Stage {
    pub origin: Point,
    pub focus: V,
    pub geometry: Mesh,
    pub original: bool,
}

impl Stage {
    pub fn build(room: &Room) -> Self {
        let origin = room
            .scene()
            .spawn
            .map(|n| (n + REGION / 2).div_euclid(REGION) * REGION);
        let original = room.layout_id() == Room::read(SAMPLE.as_bytes()).unwrap().layout_id();
        let focus = if original {
            V(0., 0.7, 0.)
        } else {
            metres(room.scene().spawn, origin)
        };
        let mut m = Mesh::default();
        let mut rng = Noise::seed(14321);
        m.sky();
        ranges(&mut m, &mut rng, focus);
        for s in room.space().solids() {
            let lo = metres(s.min, origin);
            let hi = metres(s.max, origin);
            let size = hi - lo;
            let centre = (lo + hi) * 0.5;
            if original && s.id == 1 {
                m.block(centre, size, 0x64746e, STONE);
                m.block(
                    centre + Y * (size.1 * 0.5 - 0.11),
                    size - Y * (size.1 - 0.22),
                    0x78a85d,
                    TURF,
                );
            } else if original && (2..=5).contains(&s.id) {
                let cap = 0.094;
                m.block(centre, size, 0x536872, STONE);
                m.block(
                    centre + Y * (size.1 * 0.5 - cap * 0.5 + 0.004),
                    V(size.0 + 0.028, cap, size.2 + 0.028),
                    0xd0c79f,
                    PATH,
                );
                for dir in [-1., 1.] {
                    let edge = centre + Y * (size.1 * 0.5 - 0.13);
                    m.block(
                        edge + X * (size.0 * dir * 0.5),
                        V(0.018, 0.045, size.2),
                        0xeeb64c,
                        GOLD,
                    );
                    m.block(
                        edge + Z * (size.2 * dir * 0.5),
                        V(size.0, 0.045, 0.018),
                        0xeeb64c,
                        GOLD,
                    );
                }
            } else if original {
                pillar(&mut m, lo, hi);
            } else {
                m.block(centre, size, 0x648178, STONE);
                let top = centre + Y * (size.1 * 0.5 + 0.002);
                m.quad(
                    [
                        top - X * size.0 * 0.5 - Z * size.2 * 0.5,
                        top + X * size.0 * 0.5 - Z * size.2 * 0.5,
                        top + X * size.0 * 0.5 + Z * size.2 * 0.5,
                        top - X * size.0 * 0.5 + Z * size.2 * 0.5,
                    ],
                    Y,
                    0x92b572,
                    TURF,
                );
            }
        }
        if original {
            garden(&mut m, &mut rng);
        }
        Self {
            origin,
            focus,
            geometry: m,
            original,
        }
    }
}

pub fn ranges(m: &mut Mesh, rng: &mut Noise, focus: V) {
    let sea = focus - Y * 9.;
    m.quad(
        [
            sea - X * 225. - Z * 225.,
            sea + X * 225. - Z * 225.,
            sea + X * 225. + Z * 225.,
            sea - X * 225. + Z * 225.,
        ],
        Y,
        0x28788a,
        WATER,
    );
    for i in 0..70 {
        let angle = TAU * i as f32 / 70.;
        let dist = rng.between(60., 139.);
        let foot = sea + V(angle.sin() * dist, -5., angle.cos() * dist);
        let h = rng.between(13., 51.);
        let wide = rng.between(9., 23.);
        let colour = rng.choice(&[0x47697a, 0x577789, 0x5a7686, 0x5c8590]);
        let shoulder = foot + V(rng.between(-6., 6.), h * 0.7, rng.between(-5., 5.));
        let tip = shoulder + V(rng.between(-3., 3.), h * 0.3, 0.);
        m.taper(foot, shoulder, [wide, wide * 0.36], 7, colour, STONE);
        m.taper(
            shoulder,
            tip,
            [wide * 0.37, 0.45],
            7,
            if h > 32. { 0xc1d9d9 } else { 0x79979c },
            STONE,
        );
    }
    for i in 0..24 {
        let a = i as f32 * TAU / 24.;
        let d = rng.between(93., 142.);
        let p = sea + V(a.sin() * d, rng.between(30., 48.), a.cos() * d);
        for j in -2..=2 {
            let h = if j == 0 { 5.2 } else { rng.between(1.4, 4.0) };
            m.stone(
                p + V(j as f32 * 5.4, h * 0.62, rng.between(-1., 1.)),
                V(7.9, h, 4.1),
                7,
                0xfff1cf,
                CLOUD,
            );
        }
    }
    for i in 0..32 {
        let a = i as f32 * TAU / 32.;
        let d = rng.between(30., 57.);
        let p = sea + V(a.sin() * d, -1., a.cos() * d);
        let h = rng.between(3., 19.);
        let crown = p + Y * h;
        let r = rng.between(2., 6.);
        m.taper(p, crown, [r * 1.3, r], 8, 0x506a74, STONE);
        m.taper(crown, crown + Y * 0.35, [r, r * 0.88], 8, 0x6d9c58, TURF);
        for _ in 0..6 {
            let s = rng.between(-r * 0.5, r * 0.5);
            let z = rng.between(-r * 0.5, r * 0.5);
            let height = rng.between(1.2, 5.5);
            pine(m, crown + V(s, 0.28, z), height);
        }
    }
}

pub fn pine(m: &mut Mesh, p: V, h: f32) {
    m.taper(
        p,
        p + Y * h * 0.86,
        [0.07 * h, 0.025 * h],
        6,
        0x784840,
        WOOD,
    );
    for (k, c) in [0x166365, 0x287965, 0x469565].into_iter().enumerate() {
        let base = p + Y * (h * (0.16 + k as f32 * 0.21));
        m.taper(
            base,
            base + Y * (h * 0.53),
            [h * (0.255 - k as f32 * 0.045), 0.],
            7,
            c,
            PLANT,
        );
    }
}

pub fn maple(m: &mut Mesh, p: V, rng: &mut Noise, h: f32) {
    let base = p + V(0.19, h * 0.54, 0.);
    m.taper(p, base, [h * 0.062, h * 0.038], 8, 0x533832, WOOD);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.;
        let r = if i == 0 {
            0.
        } else {
            rng.between(0.16, 0.34) * h
        };
        let tip = base
            + V(
                a.sin() * r,
                if i == 0 {
                    0.43 * h
                } else {
                    rng.between(0.05, 0.31) * h
                },
                a.cos() * r,
            );
        m.taper(
            base - Y * (h * 0.12),
            tip,
            [h * 0.03, h * 0.009],
            6,
            0x724633,
            WOOD,
        );
        let size = h * rng.between(0.17, 0.28);
        let colour = rng.choice(&[0xf6a544, 0xffca52, 0xdb7430, 0xffb635, 0xec6d2c]);
        m.stone(tip, V(size, size * 0.73, size), 8, colour, PLANT);
    }
}

fn pillar(m: &mut Mesh, lo: V, hi: V) {
    let size = hi - lo;
    let p = (lo + hi) * 0.5;
    m.block(p, size, 0x384c56, STONE);
    let w = V(size.0, 0., size.2);
    for h in [lo.1 + 0.11, hi.1 - 0.12] {
        let centre = V(p.0, h, p.2);
        m.block(centre, w + V(0.1, 0.23, 0.1), 0x8a9687, STONE);
        m.block(
            centre + Y * 0.062,
            w + V(0.114, 0.046, 0.114),
            0xe8b75d,
            GOLD,
        );
    }
    if size.1 > size.0 {
        for axis in [X, -X, Z, -Z] {
            let outward = axis
                * if axis.0 != 0. {
                    size.0 * 0.5 + 0.002
                } else {
                    size.2 * 0.5 + 0.002
                };
            let border = V(0.13, size.1 * 0.72, 0.13);
            m.block(p + outward, border, 0x697e75, STONE);
            m.rod(
                p + outward * 1.13 - Y * size.1 * 0.11,
                p + outward * 1.13 + Y * size.1 * 0.18,
                0.027,
                0xa9faf1,
                GLOW,
            );
        }
    }
}

fn garden(m: &mut Mesh, rng: &mut Noise) {
    for (a, b) in [
        (V(-5., 0., 9.), V(-5., 0., -1.)),
        (V(-5., 0., -1.), V(4., 0., -1.)),
        (V(4., 0., -1.), V(4., 0., -9.)),
    ] {
        let d = (b - a).unit();
        let right = Y.cross(d);
        for i in 0..(a - b).length() as usize {
            let p = a + d * (i as f32 + 0.5);
            m.box_axes(
                p,
                right * rng.between(1.53, 1.92),
                Y * 0.014,
                d * 0.88,
                rng.choice(&[0xd5c399, 0xbcb895, 0xcfc598]),
                PATH,
            );
            for sign in [1., -1.] {
                if rng.next() < 0.62 {
                    m.stone(
                        p + right * sign * 1.09,
                        V(0.18, 0.024, 0.17),
                        5,
                        0xb5ac8a,
                        STONE,
                    );
                }
            }
        }
    }
    for i in 0..54 {
        for axis in 0..2 {
            let (x, z) = if axis == 0 {
                (
                    -11.8 + (i % 27) as f32 * 0.9,
                    if i < 27 { -14. } else { 14. },
                )
            } else {
                (
                    if i < 27 { -12. } else { 12. },
                    -13.8 + (i % 27) as f32 * 1.06,
                )
            };
            let p = V(x, -4.4, z);
            let high = p + Y * rng.between(3.9, 4.36);
            let r = rng.between(0.68, 1.45);
            let colour = rng.choice(&[0x4d5b63, 0x738074, 0x57646a, 0x6d7873]);
            m.taper(p - Y * 6. - X * 0.14, high, [r * 1.38, r], 6, colour, STONE);
            m.taper(high, high + Y * 0.11, [r, r * 0.91], 6, 0x638e48, TURF);
        }
    }
    for &(x, z, h) in &[
        (-12.4, 2.6, 6.3),
        (11.8, -7.9, 6.8),
        (-10.8, -13.7, 5.4),
        (11.6, 11.8, 4.5),
        (-11.2, 13.6, 5.),
    ] {
        maple(m, V(x, -0.24, z), rng, h);
    }
    for &(x, z, h) in &[
        (-12.3, -8., 4.7),
        (-12., -9.5, 3.1),
        (10.4, -14., 5.),
        (12., -11., 3.),
        (12.4, 2.3, 5.6),
        (12., 4.4, 3.2),
        (-11.9, 9.3, 4.5),
        (-7., -14., 5.4),
        (-5.5, -14.2, 3.2),
    ] {
        pine(m, V(x, -0.2, z), h);
    }
    for _ in 0..1400 {
        let (x, z) = (rng.between(-11.9, 11.9), rng.between(-13.9, 13.9));
        if ((x + 5.).abs() < 1.2 && (-2.5..10.).contains(&z))
            || ((z + 1.).abs() < 1.25 && (-5.5..5.5).contains(&x))
            || ((x - 4.).abs() < 1.2 && (-11.8..0.).contains(&z))
        {
            continue;
        }
        let s = if x.abs() > 9. || z.abs() > 10. {
            1.4
        } else {
            0.76
        };
        let p = V(x, 0., z);
        let h = s * rng.between(0.07, 0.29);
        for i in 0..3 {
            let d = X.offset(i as f32 * 1.23);
            let foot = p + d * (0.09 * i as f32);
            m.tri(
                [foot - d * 0.045, foot + d * 0.045, foot + Y * h + d * 0.13],
                Y,
                rng.choice(&[0x548346, 0xa2c957, 0x509452, 0xbed358]),
                PLANT,
            );
        }
        if rng.next() < 0.12 {
            m.stone(
                p + Y * h,
                V(0.06, 0.06, 0.06),
                4,
                rng.choice(&[0xffefd1, 0xf58b36, 0xf3c641]),
                PLANT,
            );
        }
    }

    for dir in [-1., 1.] {
        let post = V(4. + dir * 2.5, 4.7, -11.);
        let rod = post + X * dir * 1.95;
        m.rod(post, rod, 0.056, 0xb08042, GOLD);
        m.stone(rod, V(0.113, 0.14, 0.113), 6, 0xffd15c, GOLD);
        let left = post + X * dir * 0.65;
        let right = rod - X * dir * 0.2;
        let d = Y * 2.34;
        m.quad([left, right, right - d, left - d], Z, 0xb33f31, CLOTH);
        m.tri(
            [right - d, left - d, (left + right) * 0.5 - d - Y * 0.59],
            Z,
            0xeea346,
            CLOTH,
        );
        let symbol = (left + right) * 0.5 - Y * 1.2 + Z * 0.014;
        m.quad(
            [
                symbol + Y * 0.6,
                symbol + X * 0.35,
                symbol - Y * 0.6,
                symbol - X * 0.35,
            ],
            Z,
            0xffca67,
            GOLD,
        );
        m.halo(symbol + Z * 0.01, X, Y, 0.37, 0xffe197, GLOW);
    }
    m.halo(V(4., 3.68, -10.93), X, Y, 0.64, 0xffd279, GLOW);
}
