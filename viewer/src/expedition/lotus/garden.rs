use super::*;

fn detail(grade: Grade) -> usize {
    match grade {
        Grade::Base => 0,
        Grade::Middle => 1,
        Grade::Native if crate::lighting::get().lean => 1,
        _ => 2,
    }
}

pub(super) fn willow(m: &mut Mesh, p: V, h: f32, seed: u32) {
    let mut rng = Noise::seed(seed * 2297);
    let d = if p.0 > 0. { -X } else { X };
    let axis = |v: f32| p + Y * (h * v) + d * (h * v * 0.17) + Z * (h * 0.052 * (11.7 * v).sin());
    let wood = 0x633d35;
    grove::bough(
        m,
        &[
            (axis(-0.13), h * 0.102),
            (axis(0.03), h * 0.083),
            (axis(0.19), h * 0.057),
            (axis(0.36), h * 0.053),
            (axis(0.55), h * 0.044),
            (axis(0.76), h * 0.024),
            (axis(1.), h * 0.005),
        ],
        13,
        wood,
    );
    for i in 0..9 {
        let dir = Z.offset(i as f32 * TAU / 9.);
        let root = p + dir * (h * rng.between(0.09, 0.18));
        grove::bough(
            m,
            &[
                (axis(0.217), h * 0.025),
                (p + dir * h * 0.068 + Y * 0.34, h * 0.024),
                (root - Y * 0.077, 0.015),
            ],
            7,
            wood,
        );
    }
    for i in 0..16 {
        let f = i as f32 / 16.;
        let dir = Z.offset(i as f32 * 2.391 + 1.5);
        let side = dir.cross(Y);
        let base = axis(0.34 + f * 0.52);
        let span = h * (0.46 - 0.27 * f) * rng.between(0.78, 1.2);
        let a = base + dir * (span * 0.34) + Y * (0.187 * h) + side * 0.29;
        let b = base + dir * (span * 0.78) + Y * (0.241 * h) - side * 0.31;
        let end = base + dir * span + Y * (0.205 * h);
        grove::bough(
            m,
            &[
                (base, h * 0.024),
                (a, h * 0.019),
                (b, h * 0.009),
                (end, 0.021),
            ],
            7,
            wood,
        );
        let q = seed * 831 + i * 2071;
        m.patch(0.21, |m, grade| {
            let n = detail(grade);
            let mut rng = Noise::seed(q);
            for j in 0..10 {
                let at = a.blend(end, j as f32 / 10.)
                    + Y * rng.between(-0.053, 0.53)
                    + side * rng.between(-0.8, 0.8);
                let top = at + Y * 0.081;
                let reach = rng.between(0.31, 0.76);
                let long = rng.between(0.64, 2.11);
                let mut leaves = Noise::seed(q * 27 + j);
                let rows = [8, 19, 38][n];
                for _ in 0..rows {
                    let forward = X.offset(leaves.next() * TAU);
                    let root =
                        top + forward * leaves.between(0., reach) + Y * leaves.between(-0.16, 0.21);
                    let leaf = V::rgb(leaves.choice(&[0xbdd961, 0x8bcb53, 0x56ad60, 0xe4df7b]));
                    grove::spray(
                        m,
                        root,
                        (forward + Y * leaves.between(-0.77, 0.59)) * leaves.between(0.22, 0.61),
                        forward.cross(Y) * [0.185, 0.098, 0.081][n],
                        V::rgb(0x144944),
                        leaf,
                        11.,
                    );
                }
                for k in 0..[1, 3, 5][n] {
                    let reach = 0.63 * reach;
                    let root = at
                        + side * leaves.between(-reach, reach)
                        + dir * leaves.between(-reach, reach);
                    let drop = long * leaves.between(0.53, 1.15);
                    let count = [6, 11, 19][n];
                    let base = V::rgb(if k % 2 == 0 { 0x9c69c6 } else { 0x836ad0 });
                    for tier in 0..count {
                        let v = tier as f32 / count as f32;
                        let d = dir.offset(2.39 * tier as f32);
                        let p = root - Y * (v * drop) + side * (0.13 * (v * 6.5 + k as f32).sin());
                        let size = (1.04 - v * 0.71) * [0.191, 0.126, 0.106][n];
                        let colour = base.blend(V::rgb(0xffdeff), v * 0.87);
                        grove::spray(
                            m,
                            p,
                            d * size - Y * (2.81 * drop / count as f32),
                            d.cross(Y) * size,
                            base * 0.78,
                            colour,
                            15.,
                        );
                    }
                }
            }
        });
    }
}

fn flower(m: &mut Mesh, p: V, r: f32, q: usize, pink: bool) {
    let mut rng = Noise::seed(p.0.to_bits() ^ p.2.to_bits());
    let base = V::rgb(if pink { 0xee5783 } else { 0xe5bc72 });
    let tip = V::rgb(if pink { 0xffc6cd } else { 0xfff9da });
    for layer in 0..3 {
        let layer = layer as f32;
        let count = if q == 0 { 5 } else { 8 };
        for i in 0..count {
            let d = Z.offset(TAU * i as f32 / count as f32 + layer * 0.44);
            let side = Y.cross(d);
            let angle = rng.between(-0.05, 0.11) + 0.33 * layer;
            let steps = [2, 3, 5][q];
            let sample = |j: usize, k: f32| {
                let u = j as f32 / steps as f32;
                let wave = (u * std::f32::consts::PI).sin().max(0.);
                let radial = u * (1.13 - 0.385 * layer) + 0.154 * wave;
                let rise = (0.25 + angle) * u + 0.126 * u.powi(3) - 0.136 * wave;
                let point = p
                    + (d * radial + side * (wave * 0.31 * k) + Y * (rise + k * k * 0.098 * wave))
                        * r;
                let n =
                    (Y * (1.1 - layer * 0.25) - d * (angle + u * 0.53) - side * k * 0.46).unit();
                let col = tip.blend(base, 0.14 + 0.6 * u.powi(3) + 0.19 * k.abs());
                (point, n, col)
            };
            for j in 0..steps {
                for k in [-1., 1.] {
                    for (a, b, c) in [
                        sample(j, 0.),
                        sample(j, k),
                        sample(j + 1, k),
                        sample(j, 0.),
                        sample(j + 1, k),
                        sample(j + 1, 0.),
                    ] {
                        m.vertex(a, b, c, 15.);
                    }
                }
            }
        }
    }
    m.stone(
        p + Y * r * 0.44,
        V(0.25, 0.335, 0.25) * r,
        6,
        0xffb42c,
        GOLD,
    );
}

fn lily(m: &mut Mesh, p: V, r: f32, seed: u32, grade: Grade) {
    let q = detail(grade);
    let mut rng = Noise::seed(seed);
    for i in 0..[4, 7, 11][q] {
        let dir = Z.offset(i as f32 * 2.41);
        let size = r * rng.between(0.52, 1.) * (1.11 - i as f32 * 0.049);
        let c = p + dir * r * (0.51 + 0.216 * i as f32) + Y * rng.between(0.011, 0.057);
        let colour = V::rgb(rng.choice(&[0x609f45, 0x99c456, 0x42764d, 0x4b9a76, 0x88be60]));
        let count = [9, 15, 27][q];
        let sample = |j: usize| {
            let a = TAU * j as f32 / count as f32 * 0.946;
            let radial = dir.offset(a);
            let rise = (0.121 + 0.055 * (9. * a).sin() + 0.066 * (4. * a).cos()) * size;
            let point = c + radial * (size * (0.96 + 0.046 * (7. * a).cos())) + Y * rise;
            (
                point,
                (Y - radial * 0.15).unit(),
                colour * (1. + 0.24 * a.cos()),
            )
        };
        for k in 0..count {
            for (v, n, tint) in [(c, Y, colour * 0.47), sample(k), sample(k + 1)] {
                m.vertex(v, n, tint, 1.);
            }
        }
        if i % 4 == 0 {
            let h = size * rng.between(0.46, 0.87);
            let b = c + Y * h + dir * (size * 0.31);
            m.rod(c - Y * 0.04, b, 0.011, 0x70a957, 1.);
            flower(m, b, size * 0.631, q, i != 4);
        }
    }
}

pub(super) fn beds(m: &mut Mesh) {
    let mut rng = Noise::seed(23013);
    for (i, (x, z, s)) in [
        (4.21, 4.15, 0.56),
        (6.45, 4.92, 0.34),
        (8.52, 2.45, 0.34),
        (-3.52, 4.88, 0.46),
        (-6.76, 4.11, 0.42),
        (8.19, -4.96, 0.32),
        (-8.44, -2.59, 0.38),
        (-3.62, -5.17, 0.43),
        (2.95, -4.63, 0.53),
        (4.45, -6.31, 0.28),
        (9.16, -8.18, 0.23),
        (-12.15, 0.13, 0.53),
        (-8.76, -5.21, 0.37),
        (-8.71, -0.73, 0.51),
        (-9.32, -5.47, 0.49),
        (-13.07, -0.18, 0.42),
        (13.3, -5.64, 0.56),
        (10.45, -1.1, 0.51),
        (-3.52, -1.72, 0.21),
        (-5.33, -4.56, 0.45),
    ]
    .into_iter()
    .enumerate()
    {
        m.patch(s * 0.22, |m, grade| {
            lily(m, V(x, 0., z), s, 1133 + i as u32 * 722, grade)
        });
    }
    for (x, z, w, d, y) in [
        (-5.92, 11.43, 7.84, 10.47, 0.5),
        (5.41, 11.36, 6.7, 10.36, 0.5),
        (-3.57, -9.3, 2.66, 6.42, 0.5),
        (3.06, -7.85, 1.7, 3.42, 0.5),
        (12.16, -13.6, 5.13, 4.54, 0.75),
        (12.26, -8.19, 4.81, 1.9, 0.75),
    ] {
        for _ in 0..(w * d * 5.9) as u32 {
            let p = V(
                x + rng.between(-w, w) * 0.5,
                y,
                z + rng.between(-d, d) * 0.5,
            );
            grove::tuft(m, p, &mut rng, 1.39);
            if rng.next() < 0.21 {
                grove::wildflower(m, p, &mut rng, 1.41);
            }
            if rng.next() < 0.031 {
                grove::border(m, p, &mut rng);
            }
        }
    }
    for (x, z) in [
        (-4., 6.),
        (6.4, 6.1),
        (-5.01, -6.),
        (4.13, -6.61),
        (11.98, -7.),
        (-9.4, -1.62),
        (-7.39, 6.3),
    ] {
        for _ in 0..41 {
            let p = V(
                x + rng.between(-1.6, 1.6),
                -0.05,
                z + rng.between(-0.35, 0.34),
            );
            let h = rng.between(0.46, 1.18);
            for _ in 0..8 {
                let d = Z.offset(rng.next() * TAU);
                let b = p + d * rng.between(0.019, 0.12);
                let tip = b + Y * h * rng.between(0.63, 1.11) + d * rng.between(0.08, 0.42);
                m.tri(
                    [b - d.cross(Y) * 0.028, b + d.cross(Y) * 0.028, tip],
                    Y,
                    rng.choice(&[0x96b13d, 0x74ac53, 0x579449, 0xabb143]),
                    PLANT,
                );
            }
            if rng.next() < 0.44 {
                m.rod(p, p + Y * h, 0.008, 0x638934, PLANT);
                for k in 0..5 {
                    let d = X.offset(k as f32 * 1.26);
                    grove::spray(
                        m,
                        p + Y * h,
                        (d + Y * 0.4) * 0.13,
                        d.cross(Y) * 0.065,
                        V::rgb(0xffbd58),
                        V::rgb(0xa88af7),
                        15.,
                    );
                }
            }
        }
    }
}
