use super::*;
use crate::mesh::{Noise, PLANT};
use std::f32::consts::TAU;

const TINTED: f32 = 11.;
const SHADE: V = V(0.38, 0.45, 0.59);
const SUN: V = V(1.12, 1.13, 1.02);
const GOLDEN: f32 = 2.3999631;

pub(super) fn build(m: &mut Mesh, form: Form, lod: usize) {
    match form {
        Form::Fir => fir(m, lod),
        Form::Maple => maple(m, lod),
        _ => meadow(m, form, lod),
    }
}

fn blade(m: &mut Mesh, base: V, delta: V, side: V, n: V, tint: V) {
    let joint = base + delta * 0.54 + Y * (side.length() * 0.23);
    let dim = tint * 0.68;
    for (p, c) in [
        (base, dim),
        (joint - side, tint * 0.88),
        (joint + side, tint),
        (joint + side, tint),
        (joint - side, tint * 0.88),
        (base + delta, tint * 1.16),
    ] {
        m.vertex(p, n, c, TINTED)
    }
}

fn fir(m: &mut Mesh, lod: usize) {
    let mut rng = Noise::seed(17171);
    for layer in 0..13 {
        let l = layer as f32 / 12.;
        let u = 0.175 + l * 0.777;
        let limbs = if layer < 9 { 8 } else { 6 };
        for i in 0..limbs {
            let phase =
                TAU * (i as f32 + rng.between(-0.27, 0.27)) / limbs as f32 + layer as f32 * GOLDEN;
            let ray = Z.offset(phase);
            let side = ray.cross(Y);
            let root = spine(Form::Fir, u + rng.between(-0.019, 0.019));
            let r = (0.193 - 0.155 * l.powf(1.48)) * rng.between(0.74, 1.10);
            let bend = rng.between(0.08, 0.36) * r;
            let middle = root + ray * r * 0.53 - Y * bend;
            let end = root + ray * r - Y * bend * 0.87 + Y * (0.019 * l * l + r * 0.061);
            let n = (Y * 0.89 + ray).unit();
            let sun = SHADE.blend(SUN, 0.23 + 0.46 * l + rng.between(0., 0.25));
            let high = root + Y * (0.077 - 0.016 * l);
            let edge = side * r * if lod == 0 { 0.35 } else { 0.28 };
            for sign in [-1., 1.] {
                let shoulder = middle + edge * sign;
                let facing = (n + side * (sign * 0.53)).unit();
                for (p, c) in [(high, sun * 1.04), (shoulder, sun * 0.7), (end, sun)] {
                    m.vertex(p, facing, c, TINTED)
                }
                if lod == 0 {
                    continue;
                }
                let mut fine =
                    Noise::seed((layer * 71 + i * 17 + if sign > 0. { 29 } else { 0 }) as u32);
                for j in 0..if lod == 1 { 2 } else { 8 } {
                    let f = [0.42, 0.73, 0.32, 0.62, 0.21, 0.85, 0.52, 0.66][j];
                    let a = high.blend(end, f) - Y * (bend * 0.41);
                    let lift = fine.between(-0.33, 0.12);
                    let delta = (ray * fine.between(0.26, 0.48)
                        + side * (sign * (0.48 - 0.31 * f))
                        + Y * lift)
                        * r;
                    let half = side * if lod == 1 { 0.145 } else { 0.085 } + ray * (-sign * 0.042);
                    blade(
                        m,
                        a,
                        delta,
                        half * r,
                        facing,
                        sun * fine.between(0.78, 1.24),
                    );
                    if lod == 2 && j % 2 == 0 {
                        let tip = a + delta * 0.54;
                        blade(
                            m,
                            tip,
                            (ray * 0.21 + side * sign * 0.08 - Y * 0.207) * r,
                            side * r * 0.041,
                            facing,
                            sun * 1.13,
                        );
                    }
                }
            }
            if lod == 2 && layer < 8 {
                bough(
                    m,
                    &[(root, 0.004), (middle, 0.0022), (end, 0.0004)],
                    3,
                    0x6f462c,
                );
            }
        }
    }
}

fn maple(m: &mut Mesh, lod: usize) {
    let mut rng = Noise::seed(0x415052);
    for k in 0..15 {
        let t = k as f32 / 14.;
        let ray = Z.offset(k as f32 * GOLDEN + rng.between(-0.28, 0.28));
        let at = spine(Form::Maple, 0.323 + t * 0.346);
        let reach = 0.245 * (1. - t * t) * rng.between(0.67, 1.04);
        let top = spine(Form::Maple, 0.483 + t * 0.476 + rng.between(-0.027, 0.03)) + ray * reach;
        let elbow = at.blend(top, 0.61) + ray * 0.034 - Y * 0.02;
        let radius = rng.between(0.12, 0.176) * (1. - t * 0.24);
        let tint = V(0.82, 0.52, 0.47).blend(V(1.11, 1.29, 1.00), t) * rng.between(0.89, 1.09);
        if lod == 0 {
            m.tri(
                [at - ray.cross(Y) * 0.009, at + ray.cross(Y) * 0.009, top],
                ray,
                0x825036,
                7.,
            );
        } else {
            bough(
                m,
                &[(at, 0.011), (elbow, 0.0071), (top, 0.002)],
                4,
                0x9a6344,
            );
        }
        cluster(m, top, radius, tint, lod, k);
    }
}
fn cluster(m: &mut Mesh, at: V, r: f32, tint: V, lod: usize, seed: u32) {
    let mut rng = Noise::seed(598_379 * seed + 71);
    let point = |i: usize| {
        let a = (i % 9) as f32 * TAU / 9. + seed as f32;
        let d = Z.offset(a);
        let u = (a * 3. + seed as f32 * 4.).sin();
        (
            at + (d * (0.77 + u * 0.12) + Y * (u * 0.21 - 0.13)) * r,
            (d + Y * 0.65).unit(),
        )
    };
    for i in 0..9 {
        let (a, na) = point(i);
        let (b, nb) = point(i + 1);
        for (p, n, c) in [
            (a, na, 0.79),
            (b, nb, 0.79),
            (at + Y * r * 0.64, Y, 1.17),
            (a, na, 0.79),
            (b, nb, 0.79),
            (at - Y * r * 0.58, -Y, 0.45),
        ] {
            m.vertex(p, n, tint * c, TINTED)
        }
    }
    for i in 0..if lod == 0 { 7 } else { 31 } {
        let z = rng.between(-0.81, 0.98);
        let d = Z.offset(GOLDEN * i as f32 + seed as f32);
        let n = (d * (1. - z * z).sqrt() + Y * z).unit();
        let side = d.cross(Y);
        let p = at + (n - Y * (z * 0.28)) * r * rng.between(0.54, 0.89);
        let face = (n + Y * 0.22).unit();
        let delta = (n * 0.451 + d * 0.094 - Y * 0.19) * r;
        let c = tint * (0.89 + z * 0.24) * rng.between(0.85, 1.19);
        blade(m, p, delta, side * r * 0.184, face, c);
        if lod < 2 {
            continue;
        }
        let mut detail = rng.clone();
        for j in 0..4 {
            let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
            let dir = (d * detail.between(0.19, 0.35)
                + side * (sign * detail.between(0.09, 0.29))
                + Y * detail.between(-0.39, 0.16))
                * r;
            let a = p + delta * (j as f32 * 0.18 + 0.06);
            let normal = (face + side * sign * 0.39).unit();
            let w = (side - d * sign * 0.34) * r * detail.between(0.07, 0.14);
            let lit = c * detail.between(0.84, 1.22);
            blade(m, a, dir, w, normal, lit);
            if j == 3 {
                for f in [-1., 1.] {
                    blade(
                        m,
                        a,
                        dir * 0.61 + w * (f * 1.44),
                        w * 0.52,
                        normal,
                        lit * 0.94,
                    );
                }
            }
        }
    }
}

fn meadow(m: &mut Mesh, form: Form, lod: usize) {
    let mut rng = Noise::seed(771);
    if form == Form::Fern {
        return fern(m, lod);
    }
    let reed = form == Form::Reed;
    let flower = matches!(form, Form::Star | Form::Lupine);
    let green = V::rgb(0x88b443);
    let tips = if flower { green } else { SUN };
    let kind = if flower { PLANT } else { TINTED };
    for i in 0..[5, 9, 16][lod] {
        let d = Z.offset(i as f32 * GOLDEN);
        let side = d.cross(Y);
        let len = rng.between(0.53, 1.27);
        let a = d * rng.between(0.019, 0.52);
        let w = side * rng.between(0.033, 0.092);
        let n = (d + Y * 0.72).unit();
        let tip = a + d * if reed { 0.4 } else { 0.64 } + Y * len * if flower { 0.56 } else { 1. };
        let b = a.blend(tip, 0.56) - d * 0.147 + Y * 0.082;
        let start = if flower { green * 0.5 } else { SHADE };
        let end = tips * rng.between(0.78, 1.15);
        if lod < 2 {
            for (p, c) in [(a - w, start), (a + w, start), (tip, end)] {
                m.vertex(p, n, c, kind)
            }
        } else {
            for (p, c) in [
                (a - w, start),
                (a + w, start),
                (b + w * 0.75, end * 0.91),
                (a - w, start),
                (b + w * 0.75, end * 0.91),
                (b - w * 0.75, end * 0.83),
                (b - w * 0.75, end * 0.83),
                (b + w * 0.75, end * 0.91),
                (tip, end),
            ] {
                m.vertex(p, n, c, kind)
            }
        }
    }
    if form == Form::Star {
        let p = Y * 1.12 + Z * 0.094;
        m.tri([-X * 0.026, X * 0.026, p], Z, 0x658335, PLANT);
        for i in 0..[5, 8, 11][lod] {
            let d = Z.offset(i as f32 * 2.51);
            let side = d.cross(Y) * 0.105;
            let end = p + d * rng.between(0.274, 0.43) + Y * rng.between(-0.073, 0.057);
            blade(m, p, end - p, side, Y, SUN);
        }
        m.tri(
            [
                p - X * 0.18 - Z * 0.079,
                p + X * 0.18 - Z * 0.079,
                p + Z * 0.19 + Y * 0.023,
            ],
            Y,
            0xffad21,
            15.,
        );
    }
    if form == Form::Lupine {
        for i in 0..3 {
            let a = Z.offset(i as f32 * TAU / 3.);
            let base = a * 0.36;
            let top = a * 0.51 + Y * (1.21 - 0.147 * i as f32);
            let side = a.cross(Y);
            m.tri(
                [base - side * 0.056, base + side * 0.056, top],
                a,
                0x6c983f,
                PLANT,
            );
            let k = [6, 12, 21][lod];
            for j in 0..k {
                let d = a.offset(j as f32 * GOLDEN);
                let u = j as f32 / k as f32;
                let pos = base.blend(top, 0.46 + 0.54 * u);
                let axis = d * (0.42 - u * 0.23) + Y * 0.089;
                let colour = V(0.65, 0.49, 0.83).blend(V(1.42, 1.82, 1.09), u);
                blade(
                    m,
                    pos,
                    axis,
                    d.cross(Y) * 0.158,
                    (d + Y * 0.58).unit(),
                    colour,
                )
            }
        }
    }
}

fn fern(m: &mut Mesh, lod: usize) {
    for i in 0..[5, 7, 10][lod] {
        let a = i as f32 * GOLDEN;
        let d = Z.offset(a);
        let side = d.cross(Y);
        let curve = |t: f32| {
            d * (t * (0.75 + 0.31 * a.sin())) + Y * (t * (1.57 - 1.27 * t) + 0.34 * a.cos() * t)
        };
        let n = (Y + d * 0.32).unit();
        blade(
            m,
            V::default(),
            curve(0.57),
            side * 0.116,
            n,
            SHADE.blend(SUN, 0.65),
        );
        blade(
            m,
            curve(0.56),
            curve(1.) - curve(0.56),
            side * 0.093,
            n,
            SUN,
        );
        if lod == 0 {
            continue;
        }
        let count = if lod == 1 { 4 } else { 8 };
        for j in 0..count {
            let u = 0.24 + j as f32 * 0.61 / count as f32;
            let base = curve(u);
            for sign in [-1., 1.] {
                let e = curve(u + 0.16) + side * (sign * 0.22 * (1.17 - u)) + Y * 0.051;
                blade(m, base, e - base, d * 0.045, n, SHADE.blend(SUN, u + 0.18));
            }
        }
    }
}
