//! Accessories for the four Emberford couriers. Parts face -Z, with +Y up.
mod crests;
mod gear;
use crate::form::*;
use std::f32::consts::{PI, TAU};

const HAIR: Paint = Paint(0xffffff, 23, 3);
const GLAZE: Paint = Paint(0xffffff, 21, 2);
const CORD: Paint = Paint(0x833432, 22, 0);

pub fn design(d: &mut Draft) {
    let axes = [X, Y, Z];
    let head = Y * 1.51 - Z * 0.03;
    mask(d.start("wayfarer", head, axes));
    eye(d.start("firefly", head + V(0.091, 0., -0.223), axes));
    let delighted = d.start("sun_arc", head + V(-0.091, 0., -0.223), axes);
    let arch = samples(9, |u| {
        V(
            (u - 0.5) * 0.081,
            (PI * u).sin() * 0.031 - 0.011,
            -0.014 + 0.004 * (2. * u - 1.).powi(2),
        )
    });
    delighted.stroke(&arch, 0.012, 8, BRIGHT);
    brim(d.start("sunshade", head, axes));
    pendant(d.start("chime", head + V(0.401, 0.143, -0.072), axes));
    let crown = head + Y * 0.239 + X * 0.129;
    crests::fox(d.start("vixen", crown, axes));
    crests::hare(d.start("leveret", crown + X * 1.35, axes));
    crests::hart(d.start("hart", crown + X * 2.52, axes));
    crests::moth(d.start("moth", crown + X * 3.84, axes));
    gear::pack(d.start("satchel", V(0., 0.986, 0.357), axes));
    gear::lamp(d.start("lampion", V(0.292, 1.014, 0.32), axes));
    gear::hammer(d.start("mallet", V(-0.69, 0.75, 0.), axes));
}

fn mask(m: &mut Form) {
    m.ball(Z * 0.012, V(0.24, 0.239, 0.221), 24, HAIR);
    m.ball(
        -Z * 0.072,
        V(0.211, 0.199, 0.179),
        24,
        Paint(0x111528, 24, 0),
    );
    for s in [-1., 1.] {
        let side = X * s;
        let tint = Paint(0x982c24, 3, 0);
        for j in 0..3 {
            let x = j as f32;
            let p = V(
                s * (0.107 + x * 0.019),
                -0.079 + x * 0.006,
                -0.222 + 0.014 * x,
            );
            m.spine(
                &[
                    (p, 0.003),
                    (p + side * 0.006 + Y * 0.013, 0.007),
                    (p + side * 0.011 + Y * 0.024, 0.003),
                ],
                6,
                tint,
            );
        }
        let first = m.mark();
        for i in 0..8 {
            let u = i as f32 / 7.;
            let a = -0.72 + u * 2.12;
            let dir = V(a.cos() * s, 0., a.sin());
            let root = dir * 0.163 + Y * 0.15;
            let peak = dir * 0.219 + Y * 0.043;
            let sweep = dir * (0.249 + 0.014 * (2. * PI * u).sin()) - Y * (0.12 + 0.068 * u);
            let tip = sweep + V(0.013 * s, -0.038 + 0.06 * u, 0.066);
            let rim = peak.blend(sweep, 0.77);
            m.spine(
                &[
                    (root, 0.034),
                    (peak, 0.057),
                    (rim, 0.049),
                    (sweep, 0.036),
                    (tip, 0.002),
                ],
                9,
                HAIR,
            );
            if i == 0 || i == 2 {
                m.spine(
                    &[
                        (peak + dir * 0.055, 0.004),
                        (rim + dir * 0.049, 0.006),
                        (sweep + dir * 0.037, 0.002),
                    ],
                    5,
                    GLAZE,
                );
            }
        }
        m.bend(first, |p| ((0.046 - p.1) / 0.225).powi(2));
        m.spine(
            &[
                (V(s * 0.014, 0.125, -0.197), 0.027),
                (V(s * 0.099, 0.126, -0.186), 0.041),
                (V(s * 0.161, 0.077, -0.161), 0.021),
                (V(s * 0.17, 0.052, -0.163), 0.001),
            ],
            8,
            HAIR,
        );
        let brow = samples(6, |t| {
            curve(
                V(s * 0.052, 0.085, -0.232),
                V(s * 0.102, 0.114, -0.212),
                V(s * 0.135, 0.093, -0.178),
                t,
            )
        });
        m.stroke(&brow, 0.007, 5, LINEN);
    }
    let p = V(0., 0.104, -0.225);
    m.jewel(p, X * 0.027, Y * 0.043, -Z * 0.016, BRASS);
    m.jewel(p - Z * 0.012, X * 0.014, Y * 0.024, -Z * 0.011, GEM);
}

fn eye(m: &mut Form) {
    let o = V::default();
    m.ball(o, V(0.046, 0.073, 0.018), 14, INK);
    m.ball(
        o - Z * 0.011,
        V(0.038, 0.063, 0.019),
        16,
        Paint(0xffc86e, 3, 0),
    );
    m.ball(V(-0.006, 0.021, -0.023), V(0.022, 0.031, 0.012), 10, BRIGHT);
}

// The perimeter rolls up at the sides, exposing the eyes from a low camera.
fn brim(m: &mut Form) {
    let arch = |a: f32, t: f32| {
        let r = 0.148 + 0.326 * t;
        let y = 0.315 - 0.201 * t + 0.049 * t * t * t + 0.023 * a.cos().powi(2) * t;
        V(r * a.cos(), y, r * a.sin())
    };
    for k in 0..20 {
        let angle = |u: f32| TAU * (k as f32 + u) / 20.;
        m.sheet(
            [3, 6],
            |u, v| arch(angle(u), v),
            if k % 2 == 0 {
                SILK
            } else {
                Paint(0xf2e0d6, 23, 1)
            },
        );
        m.stroke(&samples(6, |t| arch(angle(0.), t)), 0.004, 5, WINE);
        if k % 2 == 0 {
            let p = arch(angle(0.), 0.765) + Y * 0.007;
            let n = V(angle(0.).cos(), 0., angle(0.).sin());
            m.jewel(
                p,
                n.cross(Y) * 0.021,
                (n - Y * 0.35) * 0.043,
                Y * 0.009,
                EDGE,
            );
        }
    }
    m.lathe(
        V::default(),
        &[
            (0.131, 0.232, 0.232),
            (0.149, 0.469, 0.469),
            (0.168, 0.477, 0.477),
            (0.202, 0.32, 0.32),
            (0.286, 0.147, 0.147),
            (0.305, 0.137, 0.137),
        ],
        36,
        INK,
    );
    for (v, r, shade) in [
        (1., 0.016, BRASS),
        (0.921, 0.0065, LINEN),
        (0.611, 0.0045, BRASS),
        (0.043, 0.019, INK),
    ] {
        m.stroke(&samples(64, |t| arch(t * TAU, v)), r, 6, shade);
    }
    m.lathe(
        V::default(),
        &[
            (0.29, 0.159, 0.159),
            (0.332, 0.15, 0.15),
            (0.357, 0.079, 0.079),
            (0.369, 0.022, 0.022),
        ],
        20,
        LACQUER,
    );
    let band_height = 318.0 / 1_000.0;
    m.ring(Y * band_height, X * 0.155, Z * 0.155, 0.011, 24, BRASS);
    let pin = V(0., 0.25, -0.358);
    for s in [-1., 1.] {
        let path = |t: f32| {
            curve(
                pin,
                V(0.088 * s, 0.341, -0.338),
                V(0.172 * s, band_height, -0.288),
                t,
            )
        };
        m.sheet(
            [6, 3],
            |u, v| path(u) + V(s * 0.009, 0.059, -0.025) * (v - 0.5) * (PI * u).sin(),
            EDGE,
        );
        m.stroke(&samples(7, path), 0.007, 6, BRASS);
        let wing = |t: f32| {
            curve(
                pin - Y * 0.018,
                V(s * 0.118, 0.196, -0.411),
                V(s * 0.211, 0.25, -0.323),
                t,
            )
        };
        m.sheet(
            [8, 3],
            |u, v| wing(u) + V(s * 0.019, 0.041, -0.024) * (v - 0.5) * (PI * u).sin(),
            BRASS,
        );
        m.stroke(&samples(8, wing), 0.005, 5, EDGE);
    }
    let face = V(0., 0.93, 0.36);
    m.jewel(pin, X * 0.088, face * 0.119, -Z * 0.065, BRASS);
    m.jewel(pin - Z * 0.035, X * 0.065, face * 0.089, -Z * 0.055, INK);
    m.jewel(pin - Z * 0.068, X * 0.033, face * 0.059, -Z * 0.032, GEM);
}

fn pendant(m: &mut Form) {
    m.line(V::default(), -Y * 0.173, 0.007, CORD);
    m.ball(-Y * 0.144, V(0.033, 0.04, 0.033), 10, BRASS);
    m.ball(-Y * 0.19, V(0.018, 0.023, 0.018), 8, GEM);
    m.lathe(
        V::default(),
        &[
            (-0.307, 0.036, 0.036),
            (-0.231, 0.023, 0.023),
            (-0.204, 0.006, 0.006),
        ],
        8,
        SILK,
    );
    m.ring(-Y * 0.28, X * 0.033, Z * 0.033, 0.005, 9, EDGE);
    m.bend(0, |p| (-p.1 / 0.31).powi(2));
}
