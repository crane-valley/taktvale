use crate::stream::Grade;
use crate::{math::*, mesh::*};

pub fn eaves(m: &mut Mesh, p: V, right: V, front: V, span: f32) {
    m.patch(span * 0.046, |m, grade| {
        roof(m, p, right, front, span, grade)
    })
}
fn roof(m: &mut Mesh, p: V, right: V, front: V, span: f32, grade: Grade) {
    let at = |t: f32, s: f32| {
        p + right * span * t
            + front * s * (span * 0.169)
            + Y * span * (0.175 * t.powi(4) + 0.139 * (1. - s.abs()).powi(2))
    };
    let tiles = match grade {
        Grade::Base => 8,
        Grade::Middle => 16,
        _ => 36,
    };
    for j in 0..tiles {
        let x = j as f32 * 2. / tiles as f32 - 1.;
        let next = x + 2. / tiles as f32;
        for sign in [-1., 1.] {
            for k in 0..4 {
                let a = k as f32 * 0.25 * sign;
                let b = a + 0.25 * sign;
                let colour = if j % 3 == 0 { 0x144250 } else { 0x1c4757 };
                m.quad(
                    [at(x, a), at(x, b), at(next, b), at(next, a)],
                    Y,
                    colour,
                    STONE,
                );
                if grade != Grade::Base {
                    m.rod(at(x, a), at(x, b), span * 0.005, 0x386677, STONE);
                }
            }
            let a = at(x, sign);
            let b = at(next, sign);
            m.rod(a - Y * 0.052, b - Y * 0.052, span * 0.024, 0x163440, STONE);
            m.rod(
                a + front * (sign * 0.021 * span),
                b + front * (sign * 0.021 * span),
                span * 0.006,
                0xecab4e,
                GOLD,
            );
        }
        m.rod(at(x, 0.), at(next, 0.), span * 0.027, 0x12313d, STONE);
        m.rod(
            at(x, 0.) + Y * span * 0.023,
            at(next, 0.) + Y * span * 0.023,
            span * 0.009,
            0xc29b58,
            GOLD,
        );
    }
    for sign in [-1., 1.] {
        let peak = at(sign, 0.);
        let spire = peak + (Y * 0.14 + right * 0.072 * sign) * span;
        m.taper(peak, spire, [span * 0.046, 0.01], 8, 0xe1a548, GOLD);
        m.stone(peak, V(0.16, 0.18, 0.16), 8, 0x184344, STONE);
        for end in [-1., 1.] {
            let q = at(sign, end);
            m.rod(q, q - Y * 0.3, 0.012, 0x824126, WOOD);
            chime(m, q - Y * 0.31, 0.81);
        }
    }
}
fn chime(m: &mut Mesh, p: V, s: f32) {
    let foot = p - Y * s * 0.168;
    m.taper(p, foot, [s * 0.044, s * 0.111], 12, 0xd99240, GOLD);
    m.rod(foot, foot - Y * s * 0.027, s * 0.136, 0xeeba61, GOLD);
    m.rod(foot, foot - Y * s * 0.209, 0.011, 0xfac463, GOLD);
    m.stone(
        foot - Y * s * 0.16,
        V(0.037, 0.061, 0.037) * s,
        6,
        0x41cbb2,
        GLOW,
    );
}

pub fn ribbon(m: &mut Mesh, p: V, right: V, front: V, span: f32) {
    let cord = |t: f32| p + right * span * t + Y * t * t * span * 0.18;
    for i in 0..56 {
        let start = i as f32 / 28. - 1.;
        let end = (i + 1) as f32 / 28. - 1.;
        let c = if i % 2 == 0 { 0x94542d } else { 0xe19f53 };
        m.rod(cord(start), cord(end), 0.036, c, WOOD);
        if i % 8 == 4 {
            let q = cord(start);
            chime(m, q, 1.);
        }
        if i % 8 == 0 || i % 8 == 4 {
            continue;
        }
        let q = cord(start) - Y * 0.012;
        let colour = match i % 4 {
            0 => 0xefd477,
            1 => 0xfff2c9,
            2 => 0xb9442b,
            _ => 0xdedaca,
        };
        let w = right * 0.06;
        let a = q - Y * 0.20 + front * 0.04;
        let b = a - Y * 0.12 + front * 0.046 + right * 0.024;
        m.quad([q - w, q + w, a + w, a - w], front, colour, CLOTH);
        m.quad([a - w, a + w, b + w, b - w], front, colour, CLOTH);
    }
}

pub fn embroidery(m: &mut Mesh, p: V, right: V, front: V, w: f32, h: f32) {
    let z = front * 0.009;
    let ink = p + z;
    for s in [-1., 1.] {
        let edge = ink + right * w * s * 0.91;
        m.quad(
            [
                edge,
                edge + right * 0.022,
                edge + right * 0.022 - Y * h,
                edge - Y * h,
            ],
            front,
            0xf5bc58,
            GOLD,
        );
        let base = ink - Y * h * 0.77 + right * w * s * 0.1;
        for j in 0..3 {
            let d = j as f32 * 0.102;
            let q = base - Y * d;
            m.tri(
                [
                    q,
                    q + right * s * w * 0.67 + Y * w * 0.49,
                    q + right * s * w * 0.44 + Y * w * 0.16,
                ],
                front,
                0xe6a34a,
                GOLD,
            );
        }
    }
    let top = ink - Y * 0.11;
    for off in [0.0, 0.114] {
        m.box_axes(
            top - Y * off,
            right * w * 1.9,
            Y * 0.033,
            front * 0.016,
            0xecc36f,
            GOLD,
        );
    }
}
