use super::*;
use std::f32::consts::{PI, TAU};

pub(super) fn tunic(m: &mut Form) {
    let o = V::default();
    m.lathe(
        o,
        &[
            (-0.138, 0.241, 0.185),
            (-0.114, 0.26, 0.191),
            (0.076, 0.195, 0.154),
            (0.182, 0.18, 0.141),
            (0.347, 0.226, 0.154),
            (0.443, 0.237, 0.151),
            (0.5, 0.138, 0.103),
        ],
        20,
        NAVY,
    );
    for i in 0..10 {
        let a = TAU * i as f32 / 10.;
        let skirt = |u: f32, v: f32| {
            let t = a + 0.596 * (u - 0.5) - 0.19 * v;
            let k = (u * 2. - 1.).powi(2);
            V(
                (0.196 + v * 0.102) * t.cos(),
                0.103 - v * (0.268 - 0.027 * k),
                (0.155 + 0.048 * v) * t.sin(),
            )
        };
        m.sheet([3, 4], skirt, if i % 2 == 0 { WINE } else { SILK });
        m.stroke(&samples(4, |u| skirt(u, 0.98)), 0.009, 5, BRASS);
    }
    m.lathe(
        o,
        &[
            (0.052, 0.218, 0.17),
            (0.065, 0.229, 0.184),
            (0.149, 0.212, 0.17),
            (0.163, 0.194, 0.156),
        ],
        20,
        DARK,
    );
    m.ring(Y * 0.144, X * 0.218, Z * 0.173, 0.009, 20, BRASS);
    m.ring(Y * 0.066, X * 0.227, Z * 0.185, 0.007, 20, BRASS);
    for i in -2..=2 {
        let a = i as f32 * 0.55;
        let n = V(a.sin(), 0., -a.cos());
        let p = V(0.218 * n.0, 0.11, 0.184 * n.2);
        m.jewel(p, n.cross(Y) * 0.038, Y * 0.046, n * 0.012, BRASS);
    }
    let p = V(0., 0.115, -0.189);
    m.ring(p, X * 0.071, Y * 0.071, 0.012, 12, BRASS);
    m.jewel(p, X * 0.067, Y * 0.075, -Z * 0.025, JADE);
    let q = V(0.208, 0.045, -0.068);
    m.lathe(
        q,
        &[
            (-0.089, 0.033, 0.056),
            (-0.06, 0.063, 0.105),
            (0.047, 0.066, 0.109),
            (0.083, 0.05, 0.09),
        ],
        10,
        Paint(0x8b4531, 22, 0),
    );
    m.ball(
        q + Y * 0.033,
        V(0.071, 0.066, 0.113),
        10,
        Paint(0xab6235, 22, 0),
    );
    m.jewel(q + X * 0.071, Y * 0.022, Z * 0.022, X * 0.008, EDGE);
    for s in [-1., 1.] {
        let a = V(-0.173 * s, 0.182, -0.089);
        let b = V(0., 0.293, -0.174);
        let c = V(0.237 * s, 0.467, -0.069);
        let strap = |u: f32, t: f32| {
            curve(a, b - Z * 0.058, c, t) + Y * ((u - 0.5) * 0.059) - Z * (s * 0.009)
        };
        m.sheet([2, 9], strap, DARK);
        for u in [0., 1.] {
            m.stroke(&samples(9, |v| strap(u, v)), 0.006, 5, BRASS);
        }
    }
    for i in 0..3 {
        let f = i as f32;
        m.rings(
            24,
            4,
            |j, t| {
                let r = [0.221, 0.264, 0.266, 0.22][j] - 0.012 * f;
                let y = 0.396 + f * 0.062 + 0.029 * j as f32 + 0.043 * (t + f * 0.77).sin();
                V(r * t.cos(), y, r * 0.847 * t.sin())
            },
            if i == 0 {
                Paint(0xde8e3c, 23, 0)
            } else {
                LINEN
            },
            true,
        );
    }
    let charm = V(-0.118, 0.391, -0.185);
    m.ball(charm, V(0.065, 0.067, 0.04), 12, BRASS);
    m.jewel(charm - Z * 0.035, X * 0.036, Y * 0.051, -Z * 0.022, GEM);
}

fn at(u: f32, t: f32) -> V {
    let w = 0.17 + 0.227 * t + 0.028 * (t * PI).sin();
    let x = u * w + 0.041 * t * t;
    let hem = 0.146 * u.abs() + 0.025 * (u * PI * 2.0).sin();
    let y = -0.95 * t + hem * t.powi(4);
    let folds = (u * PI * 3.03 - 0.56 * t).cos() * 0.026 * (0.25 + t);
    V(
        x,
        y,
        0.053 + 0.114 * t + 0.105 * (PI * 0.74 * t).sin() + folds - 0.102 * u * u,
    )
}

pub(super) fn mantle(m: &mut Form) {
    let start = m.mark();
    let shape = |u: f32, t: f32| at(u * 2. - 1., t);
    m.sheet([32, 12], shape, SILK);
    for (t, r, colour) in [
        (1., 0.012, LINEN),
        (0.944, 0.008, BRASS),
        (0.882, 0.006, WINE),
    ] {
        m.stroke(&samples(32, |u| shape(u, t) + Z * 0.003), r, 5, colour);
    }
    for s in [-1., 1.] {
        m.stroke(&samples(12, |v| at(s, v)), 0.011, 6, WINE);
        m.stroke(
            &samples(12, |v| at(0.93 * s, v) + Z * 0.003),
            0.006,
            5,
            BRASS,
        );
        for k in 0..4 {
            let n = k as f32;
            let tail = |a: f32, b: f32| {
                let w = 0.138 * (1. - b * 0.92);
                let h = 0.504 + n * 0.069 + b * (0.251 - n * 0.031);
                let u = (0.151 + 0.153 * n) * (1. - 0.55 * b) + w * (a - 0.5);
                at(u * s, h) + Z * 0.011
            };
            m.sheet([3, 6], tail, if k == 0 { LINEN } else { BRASS });
        }
        m.stroke(
            &samples(14, |u| {
                at(
                    s * (0.126 + 0.56 * u),
                    0.43 + 0.13 * u - 0.06 * (u * PI).sin(),
                ) + Z * 0.012
            }),
            0.012,
            5,
            LINEN,
        );
        let corner = at(s, 1.);
        m.ball(corner, V(0.026, 0.033, 0.024), 8, EDGE);
        m.line(corner, corner - Y * 0.061, 0.009, DARK);
        m.jewel(corner - Y * 0.084, X * 0.021, Y * 0.037, Z * 0.021, JADE);
    }
    // A sickle moon below the scroll, embroidered directly on the folds.
    for (r, shade) in [(0.195, INK), (0.166, LINEN)] {
        m.sheet(
            [28, 3],
            |u, v| {
                let a = PI * (0.08 + 0.84 * u);
                let w = r - (0.018 + 0.043 * a.sin()) * v;
                at(2.88 * w * a.cos(), 0.557 + w * a.sin())
                    + Z * (0.018 + 0.008 * v + if shade == LINEN { 0.012 } else { 0. })
            },
            shade,
        );
    }
    for s in [-1., 1.] {
        let flight = |u: f32, v: f32| {
            let b = (v - 0.5) * (0.025 + 0.169 * (u * PI).sin());
            at(
                s * (0.089 + 0.766 * u),
                0.375 + 0.17 * (u * PI * 0.78).sin() + b,
            ) + Z * 0.017
        };
        m.sheet([14, 4], flight, WINE);
        m.stroke(
            &samples(14, |u| flight(u, 0.88) + Z * 0.007),
            0.008,
            5,
            LINEN,
        );
    }
    let p = at(0., 0.511) + Z * 0.009;
    m.jewel(p, X * 0.068, Y * 0.114 - Z * 0.019, Z * 0.022, LINEN);
    m.jewel(
        p + Z * 0.016,
        X * 0.038,
        Y * 0.069 - Z * 0.008,
        Z * 0.014,
        INK,
    );
    m.jewel(p + Z * 0.031, X * 0.019, Y * 0.043, Z * 0.008, GEM);
    m.bend(start, |v| (-v.1 * 1.106).clamp(0., 1.).powi(2));
    let p = V(-0.008, -0.173, 0.203);
    let across = V(0.989, 0.142, 0.);
    let down = V(0.142, -0.989, 0.);
    m.spine(
        &[
            (p - across * 0.283, 0.079),
            (p - across * 0.263, 0.088),
            (p + across * 0.266, 0.088),
            (p + across * 0.282, 0.081),
        ],
        16,
        Paint(0x744238, 22, 0),
    );
    for s in [-1., 1.] {
        let q = p + across * (0.281 * s);
        m.line(q, q + across * (s * 0.025), 0.086, BRASS);
        m.line(
            q + across * (s * 0.025),
            q + across * (s * 0.031),
            0.051,
            LINEN,
        );
        let a = p + across * (0.169 * s);
        m.line(a - across * 0.028, a + across * 0.028, 0.102, DARK);
        m.jewel(a + Z * 0.101, across * 0.029, down * 0.035, Z * 0.012, EDGE);
    }
    let flap = p + Z * 0.097;
    m.jewel(flap, across * 0.094, down * 0.071, Z * 0.017, BRASS);
    m.jewel(
        flap + Z * 0.018,
        across * 0.051,
        down * 0.043,
        Z * 0.011,
        JADE,
    );
}
