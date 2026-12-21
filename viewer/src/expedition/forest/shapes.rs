use super::trees::skeleton::{Crown, Limb, SLOTS};
use super::*;
use crate::mesh::{Noise, PLANT};
use std::f32::consts::TAU;

const TINTED: f32 = 11.;
const SHADE: V = V(0.38, 0.45, 0.59);
const SUN: V = V(1.12, 1.13, 1.02);
const GOLDEN: f32 = 2.3999631;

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

pub(super) fn crown(
    m: &mut Mesh,
    form: Form,
    s: &trees::Species,
    crown: &Crown,
    base: usize,
    lod: usize,
) {
    for (i, b) in crown.limbs.iter().enumerate() {
        let start = m.data.len();
        if form == Form::Fir {
            fir(m, b, lod, s.wood());
        } else {
            maple(m, b, lod, s.wood());
        }
        let index = base + i;
        debug_assert!(index > 0 && index < SLOTS);
        for v in m.data[start..].as_chunks_mut::<40>().0 {
            // The integer part remains the scene material. Nine exact fraction bits select a pivot.
            let kind = f32::from_ne_bytes(v[36..].try_into().unwrap());
            v[36..].copy_from_slice(&(kind + index as f32 / SLOTS as f32).to_ne_bytes());
        }
    }
}

fn spray(m: &mut Mesh, root: V, tip: V, wing: V, face: V, colour: V, layer: u32) {
    let shade = colour * 0.72;
    let base = 40. + 4. * layer as f32;
    let left = (face - wing.unit() * 0.32).unit();
    let right = (face + wing.unit() * 0.32).unit();
    for (p, n, c, k) in [
        (root - wing, left, shade, 0.),
        (root + wing, right, shade, 1.),
        (tip - wing, left, colour, 2.),
        (tip - wing, left, colour, 2.),
        (root + wing, right, shade, 1.),
        (tip + wing, right, colour * 1.08, 3.),
    ] {
        m.vertex(p, n, c, base + k);
    }
}
fn fir(m: &mut Mesh, b: &Limb, lod: usize, wood: u32) {
    let mut rng = Noise::seed(b.seed ^ 0xddde123);
    let side = b.ray.cross(Y);
    let facing = (Y * 0.89 + b.ray).unit();
    let sun = SHADE.blend(SUN, 0.42 + 0.37 * b.t + rng.between(0.02, 0.27));
    let root = b.root + Y * (0.026 - 0.009 * b.t);
    let end = b.tip + (b.tip - b.root) * 0.19;
    let reach = side * b.radius * 1.83;
    spray(m, root, end, reach, facing, sun * 1.11, b.seed & 1);
    spray(
        m,
        b.root,
        end,
        side * b.radius * 0.44 + Y * (b.radius * 0.85 + 0.016),
        facing,
        sun * 0.93,
        1 - (b.seed & 1),
    );
    if lod == 0 {
        return;
    }
    if lod == 2 && b.t < 0.82 {
        bough(
            m,
            &[(b.root, 0.004), (b.elbow, 0.0022), (b.tip, 0.00038)],
            3,
            wood,
        );
    }
    for (i, shoot) in b.shoots.iter().enumerate() {
        if lod == 1 && i % 4 > 1 {
            continue;
        }
        let delta = shoot.end - shoot.start;
        let wide = delta.cross(Y).unit() * shoot.width;
        let c = sun * rng.between(0.88, 1.21);
        let n = (facing + delta.unit() * 0.38).unit();
        spray(
            m,
            shoot.start,
            shoot.end + delta * 0.36,
            wide * 2.78,
            n,
            c,
            (i as u32) & 1,
        );
        if lod == 2 {
            let twig = shoot.start + delta * 0.37;
            let bud = delta * 0.66 + wide * 1.1 - Y * shoot.width * 0.83;
            blade(m, twig, bud, wide * 0.55, n, c * 1.17);
        }
    }
}
fn maple(m: &mut Mesh, b: &Limb, lod: usize, wood: u32) {
    let side = b.ray.cross(Y);
    let tint = V(0.83, 0.65, 0.64).blend(V(1.05, 1.22, 1.08), b.t);
    if lod == 0 {
        m.tri(
            [b.root - side * 0.01, b.root + side * 0.01, b.tip],
            b.ray,
            wood,
            7.,
        );
    } else {
        bough(
            m,
            &[(b.root, 0.011), (b.elbow, 0.0068), (b.tip, 0.002)],
            4,
            wood,
        );
    }
    cluster(m, b.tip, b.radius, tint, lod, b.seed);
    for (i, s) in b.shoots.iter().enumerate() {
        if lod > 0 {
            bough(m, &[(s.start, 0.0036), (s.end, 0.00095)], 3, wood);
        }
        cluster(
            m,
            s.end,
            s.width,
            tint * 0.96,
            lod,
            b.seed.wrapping_add(1 + i as u32),
        );
    }
}

fn cluster(m: &mut Mesh, at: V, r: f32, tint: V, lod: usize, seed: u32) {
    let mut rng = Noise::seed(seed.wrapping_mul(598379).wrapping_add(71));
    let phase = rng.between(0., TAU);
    let r = r * [1.068, 1.022, 1.][lod];
    for i in 0..[7, 10, 14][lod] {
        let z = [
            0.69, -0.17, 0.21, -0.64, 0.33, -0.47, 0.95, 0.18, -0.51, 0.42, -0.81, 0.73, 0.05, -0.2,
        ][i];
        let d = Z.offset(GOLDEN * i as f32 + phase);
        let side = d.cross(Y);
        let n = (d * (1.0f32 - z * z).sqrt() + Y * z).unit();
        let base = at - n * r * 0.11;
        let tip = at + (n - Y * (z * 0.26 + 0.13)) * r * rng.between(1.03, 1.34);
        let wide = (side + Y * rng.between(-0.41, 0.41)).unit() * r * rng.between(0.68, 0.93);
        let face = (n + Y * 0.61).unit();
        let c = tint * (1.13 + z * 0.13) * rng.between(0.94, 1.13);
        spray(
            m,
            base,
            tip,
            wide,
            face,
            c,
            2 + ((i as u32 + seed.wrapping_shr(1)) & 1),
        );
        if lod == 2 {
            let arm = base.blend(tip, 0.53);
            let dir = tip - arm + side * (0.28 * r);
            blade(m, arm, dir, wide * 0.109, face, c);
        }
    }
}

pub(super) fn meadow(m: &mut Mesh, form: Form, lod: usize) {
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
