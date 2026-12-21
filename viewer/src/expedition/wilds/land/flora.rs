use super::*;
use crate::forest::{Form, Plant};
use std::f32::consts::TAU;

pub(super) fn pine(m: &mut Mesh, base: V, h: f32, rng: &mut Noise) {
    let yaw = rng.next() * TAU;
    let tint = rng.choice(&[
        0x51895f, 0x3b7763, 0x426858, 0x56895c, 0x74955d, 0xec9840, 0x528863, 0xb7612f,
    ]);
    Plant::new(Form::Fir, base, h, h * rng.between(0.68, 0.965), yaw, tint).plant(m);
}
pub(super) fn aspen(m: &mut Mesh, base: V, h: f32, rng: &mut Noise) {
    let yaw = rng.next() * TAU;
    let tint = rng.choice(&[
        0xe64b28, 0xf97325, 0xf8a328, 0xdfaa21, 0xfabb38, 0xe38e19, 0xd85e2b,
    ]);
    Plant::new(Form::Maple, base, h, h * rng.between(0.78, 1.04), yaw, tint).plant(m);
}
pub(super) fn grove(m: &mut Mesh, chart: Chart, x: i32, z: i32) {
    let mut rng = Noise::seed(chart.hash(x, z));
    for i in 0..17 {
        let u = x as f32 + rng.next() * 32.;
        let v = z as f32 + rng.next() * 32.;
        let s = chart.site(u.round() as i32, v.round() as i32);
        let h = rng.between(4.3, 11.7);
        if chart.reserved(u, v, 3.2) || s.bank < 1.3 || s.trail < 3. || s.bank < 12. && i > 5 {
            continue;
        }
        let at = V(u, chart.ground(u, v), v);
        let mut tree = Noise::seed(chart.hash(u.round() as i32, v.round() as i32) ^ 0x1704644d);
        if i % 5 == 0 {
            aspen(m, at, h * 0.88, &mut tree);
        } else {
            pine(m, at, h, &mut tree);
        }
    }
    for i in 0..11 {
        let u = x as f32 + rng.next() * 32.;
        let v = z as f32 + rng.next() * 32.;
        let s = chart.site(u.round() as i32, v.round() as i32);
        let at = V(u, chart.ground(u, v), v);
        let r = rng.between(0.31, 0.75) + s.y.clamp(0., 9.) * rng.between(0.07, 0.38);
        let c = rng.choice(&[0x85776b, 0x5b6766, 0x81817a, 0x646764]);
        if chart.reserved(u, v, 2.7) || s.trail < 2.1 {
            continue;
        }
        let rise = if i < 3 && s.y > 4. { r * 2.1 } else { r * 0.83 };
        m.stone(at, V(r * 1.31, rise, r * 0.9), 6, c, 14.);
        if i % 3 == 0 {
            m.stone(
                at + X * r + Z * 0.53,
                V(r * 0.43, rise * 0.64, r * 0.48),
                5,
                0x70665c,
                14.,
            );
        }
    }
}

fn stalk(m: &mut Mesh, at: V, reed: bool, i: i32, rng: &mut Noise) {
    let yaw = rng.next() * TAU;
    let r = rng.between(0.81, 1.22);
    let (form, h, w, c) = if reed {
        (
            Form::Reed,
            0.62,
            0.34,
            rng.choice(&[0x78a157, 0xa9bc52, 0xb69549]),
        )
    } else if i % 31 == 0 {
        (
            Form::Fern,
            0.51,
            0.43,
            rng.choice(&[0x709d38, 0x9fb741, 0x739f46]),
        )
    } else if i % 23 == 0 {
        (
            Form::Lupine,
            0.56,
            0.20,
            rng.choice(&[0xb463aa, 0x766bcd, 0x8169bd, 0x7863c4]),
        )
    } else if i % 6 == 3 {
        (
            Form::Star,
            0.31,
            0.22,
            rng.choice(&[0xffefcd, 0xffbf46, 0xfff1c4, 0xfffcff, 0xeba2a1]),
        )
    } else {
        (
            Form::Tussock,
            rng.between(0.13, 0.34),
            0.25,
            rng.choice(&[0xa2ba43, 0x859d37, 0xd2b14e, 0x95b74e, 0x77ac4c]),
        )
    };
    Plant::new(form, at, h * r, w * r, yaw, c).plant(m);
}
pub(super) fn field(chart: Chart, key: Coord, lean: bool) -> Mesh {
    let mut m = Mesh::default();
    let [x, z] = key.map(|i| i * PATCH);
    let mut rng = Noise::seed(chart.hash(x, z) ^ 0xd1b54a35);
    let n = if lean { 345 } else { 1060 };
    for i in 0..n {
        let mut detail = Noise::seed(
            chart
                .hash(x, z)
                .wrapping_add((i as u32).wrapping_mul(0x68e31da4)),
        );
        let u = x as f32 + rng.next() * PATCH as f32;
        let v = z as f32 + rng.next() * PATCH as f32;
        let s = chart.site(u.round() as i32, v.round() as i32);
        let at = V(u, chart.ground(u, v), v);
        if i % 19 == 0 {
            let r = detail.between(0.035, 0.17);
            let c = detail.choice(&[0x88867a, 0xae9b80, 0x5f6658, 0xb5ab9c]);
            m.stone(at, V(1.6 * r, 0.63 * r, r), 4, c, 14.);
        }
        if chart.reserved(u, v, 0.) || at.1 < 0.02 || s.trail < 0.88 + detail.next() * 0.54 {
            continue;
        }
        let reed = s.bank < 1.75;
        stalk(&mut m, at - Y * 0.023, reed, i, &mut detail);
    }
    m
}
