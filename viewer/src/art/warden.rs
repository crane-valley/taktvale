mod cloak;
mod head;
use crate::form::*;

pub fn design(d: &mut Draft) {
    let upright = [X, Y, Z];
    let down = [X, -Y, Z];
    let hip = Y * 0.804;
    cloak::tunic(d.start("tunic", hip, upright));
    cloak::mantle(d.start("mantle", V(0., 1.238, 0.137), upright));
    head::mask(d.start("mask", V(0., 1.492, -0.03), upright));
    head::hat(d.start("hat", V(0., 1.492, -0.03), upright));
    let m = d.start("trouser", V(0.117, 0.804, 0.), down);
    m.lathe(
        V::default(),
        &[
            (-0.02, 0.101, 0.109),
            (0.086, 0.127, 0.129),
            (0.204, 0.114, 0.119),
            (0.32, 0.076, 0.084),
            (0.355, 0.069, 0.075),
        ],
        12,
        NAVY,
    );
    m.ring(Y * 0.234, X * 0.111, Z * 0.114, 0.014, 12, WINE);
    m.ring(Y * 0.28, X * 0.095, Z * 0.102, 0.008, 12, BRASS);
    let m = d.start("greave", V(0.12, 0.457, -0.026), down);
    m.lathe(
        V::default(),
        &[
            (-0.033, 0.088, 0.089),
            (0.041, 0.113, 0.106),
            (0.207, 0.091, 0.095),
            (0.334, 0.073, 0.071),
        ],
        12,
        DARK,
    );
    m.ball(V(0., 0.015, -0.055), V(0.102, 0.126, 0.072), 10, INK);
    m.jewel(
        V(0., 0.021, -0.121),
        X * 0.065,
        Y * 0.098,
        -Z * 0.026,
        BRASS,
    );
    m.jewel(V(0., 0.021, -0.14), X * 0.034, Y * 0.059, -Z * 0.018, JADE);
    for i in 0..3 {
        let h = 0.136 + i as f32 * 0.048;
        m.ring(
            Y * h,
            X * (0.102 - i as f32 * 0.006),
            Z * 0.103,
            0.009,
            12,
            if i == 1 { BRASS } else { SILK },
        );
    }
    let m = d.start("boot", V(0.123, 0.119, 0.), upright);
    let p = V(0., 0., -0.054);
    m.lathe(
        p,
        &[
            (-0.119, 0.089, 0.16),
            (-0.098, 0.11, 0.179),
            (-0.067, 0.115, 0.18),
            (-0.047, 0.098, 0.154),
        ],
        14,
        INK,
    );
    m.lathe(
        p,
        &[
            (-0.068, 0.112, 0.176),
            (-0.007, 0.115, 0.171),
            (0.051, 0.091, 0.124),
        ],
        14,
        Paint(0x6c3330, 22, 0),
    );
    m.ball(p - Z * 0.113 - Y * 0.013, V(0.1, 0.058, 0.097), 14, BRASS);
    m.ring(p - Y * 0.069, X * 0.111, Z * 0.177, 0.006, 16, BRASS);
    m.ring(Y * 0.047 - Z * 0.026, X * 0.092, Z * 0.108, 0.016, 16, DARK);
    let m = d.start("sleeve", V(0.232, 1.222, -0.014), down);
    m.lathe(
        V::default(),
        &[
            (-0.045, 0.075, 0.076),
            (0.11, 0.125, 0.131),
            (0.192, 0.12, 0.119),
            (0.256, 0.091, 0.092),
        ],
        12,
        NAVY,
    );
    m.ball(V(0.008, 0., 0.), V(0.139, 0.115, 0.161), 20, LACQUER);
    m.ring(Y * 0.039 + X * 0.01, X * 0.135, Z * 0.155, 0.005, 20, EDGE);
    for s in [-1., 1.] {
        let strap = samples(12, |t| {
            let a = (t * 0.69 + 0.24) * std::f32::consts::PI;
            V(
                0.012 + 0.076 * a.cos(),
                -0.116 * a.sin(),
                0.137 * s * a.cos(),
            )
        });
        m.stroke(&strap, 0.009, 6, BRASS);
    }
    m.ring(
        Y * 0.055 + X * 0.008,
        X * 0.127,
        Z * 0.147,
        0.011,
        20,
        BRASS,
    );
    m.jewel(V(0.146, 0., 0.), Z * 0.075, Y * 0.094, X * 0.027, EDGE);
    m.jewel(V(0.172, 0., 0.), Z * 0.043, Y * 0.054, X * 0.014, JADE);
    m.ring(Y * 0.177, X * 0.117, Z * 0.122, 0.015, 12, SILK);
    let m = d.start("gauntlet", V(0.308, 0.978, -0.018), down);
    m.lathe(
        V::default(),
        &[
            (-0.037, 0.067, 0.067),
            (0.069, 0.092, 0.097),
            (0.205, 0.064, 0.072),
        ],
        12,
        DARK,
    );
    for (i, h) in [0.027, 0.082, 0.137].into_iter().enumerate() {
        let r = 0.104 - i as f32 * 0.009;
        m.lathe(
            Y * h,
            &[(0., r, r), (0.051, r - 0.011, r - 0.013)],
            12,
            if i == 1 { JADE } else { INK },
        );
        m.ring(Y * h, X * r, Z * r, 0.009, 12, BRASS);
    }
    let m = d.start("glove", V(0.316, 0.79, -0.143), upright);
    m.ball(V::default(), V(0.079, 0.091, 0.072), 10, DARK);
    m.ball(V(0.046, 0.016, 0.), V(0.053, 0.084, 0.08), 9, INK);
    for i in 0..3 {
        m.ball(
            V(0.007, -0.016, -0.041 + i as f32 * 0.042),
            V(0.076, 0.062, 0.033),
            7,
            Paint(0x7e4837, 22, 0),
        );
    }
    m.ball(V(-0.042, 0.033, -0.042), V(0.055, 0.043, 0.054), 8, DARK);
    grip(d.start("grip", V(0.324, 0.793, -0.177), [X, -Z, Y]));
    blade(d.start("sabre", V(0.324, 0.793, -0.342), [X, -Z * 0.835, Y]));
}

fn grip(m: &mut Form) {
    m.line(-Y * 0.21, Y * 0.139, 0.033, DARK);
    for i in 0..8 {
        m.ring(
            Y * (i as f32 * 0.04 - 0.182),
            X * 0.033,
            Z * 0.033,
            0.007,
            8,
            BRASS,
        );
    }
    m.jewel(-Y * 0.214, X * 0.054, Y * 0.075, Z * 0.052, BRASS);
    m.ball(-Y * 0.254, V(0.029, 0.037, 0.029), 8, GEM);
    for s in [-1., 1.] {
        let guard = [
            V(0., 0.121, 0.),
            V(0.09 * s, 0.14, 0.),
            V(0.139 * s, 0.184, 0.),
            V(0.186 * s, 0.183, 0.),
        ];
        m.spine(
            &[
                (guard[0], 0.049),
                (guard[1], 0.032),
                (guard[2], 0.022),
                (guard[3], 0.003),
            ],
            7,
            BRASS,
        );
        m.jewel(
            V(0., 0.147, s * 0.042),
            X * 0.084,
            Y * 0.112,
            Z * (s * 0.029),
            EDGE,
        );
        m.jewel(
            V(0., 0.147, s * 0.065),
            X * 0.046,
            Y * 0.074,
            Z * (s * 0.018),
            JADE,
        );
    }
}

fn blade(m: &mut Form) {
    let outline = |t: f32| {
        (
            0.074 * (1. - 0.28 * t) * (1. - t.powi(7)) + 0.0015,
            t,
            0.071 * t * t * (1. - t),
        )
    };
    for s in [-1., 1.] {
        for side in [-1., 1.] {
            let ribbon = |u: f32, t: f32| {
                let (r, h, x) = outline(t);
                V(x + side * r * u, h, s * 0.031 * (1. - u) * (1. - 0.92 * t))
            };
            m.sheet(
                [1, 14],
                |u, t| ribbon(0.74 * u, t),
                if side > 0. {
                    Paint(0x73ccd0, 21, 0)
                } else {
                    Paint(0xc3edf0, 21, 0)
                },
            );
            m.sheet(
                [1, 14],
                |u, t| ribbon(0.74 + 0.26 * u, t),
                Paint(0xfff7dc, 21, 0),
            );
        }
        m.sheet(
            [2, 16],
            |u, v| {
                let t = v * 0.845;
                let (r, h, x) = outline(t);
                let k = (u - 0.5) * (1. - v * 0.84) * 0.20;
                V(
                    x + r * k,
                    h,
                    s * (0.031 * (1. - k.abs()) * (1. - 0.92 * t) + 0.0014),
                )
            },
            GEM,
        );
    }
}
