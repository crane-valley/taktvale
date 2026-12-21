use super::*;
use crate::{grove, stream::Grade};
use std::f32::consts::TAU;

pub fn position([x, z]: Cell) -> V {
    on((f32::from(x) - 256.) * 0.25, (f32::from(z) - 256.) * 0.25)
}

fn height(x: f32, z: f32) -> f32 {
    let edge = ((x.abs().max(z.abs()) - 65.) * 0.18).clamp(0., 1.);
    let rise = ((x * x + z * z).sqrt() * 0.054 - 0.31).clamp(0., 1.);
    let hills = (x * 0.131 + 0.54 * (z * 0.23).cos()).sin() * 1.22
        + (z * 0.14).sin() * 1.25
        + (x * 0.26 + z * 0.17).cos() * 0.49
        + (x * 0.45 - z * 0.31).sin() * 0.16;
    rise * (hills + 0.99) - edge * 11.
}
pub(super) fn on(x: f32, z: f32) -> V {
    V(x, height(x, z), z)
}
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
    m.block(V(0., -4.68, 0.), V(480., 0.18, 480.), 0x258994, WATER);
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

fn meadow(m: &mut Mesh) {
    for i in -8..8 {
        for j in -8..8 {
            let near = (-2..2).contains(&i) && (-2..2).contains(&j);
            let seed = 101 + (i + 8) * 16 + j + 8;
            m.patch(if near { 0.101 } else { 0.21 }, |m, g| {
                let mut r = Noise::seed(seed as u32);
                let count = match g {
                    Grade::Base => 9,
                    Grade::Middle => 38,
                    Grade::Fine => 151,
                    Grade::Native if crate::lighting::get().lean => 13,
                    Grade::Native => 39,
                } * if near { 3 } else { 1 };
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
            });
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

fn wood(m: &mut Mesh) {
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
            grove::maple(m, at, &mut r, h * 0.83)
        } else {
            grove::pine(m, at, h);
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
        grove::maple(m, p, &mut r, h);
        grove::border(m, p + X * 0.83, &mut r);
        grove::border(m, p - X * 0.72, &mut r);
    }
}

pub fn build(mut m: Mesh) -> Mesh {
    if m.archive.is_some() {
        return m;
    }
    m.sky();
    earth(&mut m);
    walking_stones(&mut m);
    meadow(&mut m);
    crate::landscape::mountains(&mut m, V::default());
    wood(&mut m);
    super::mill::tower(&mut m, hub());
    m
}
pub fn hub() -> V {
    on(-4.96, -8.3) + Y * 3.41 + Z * 1.23
}
