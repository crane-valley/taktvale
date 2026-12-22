use super::*;
use std::f32::consts::{PI, TAU};

pub(super) fn mask(m: &mut Form) {
    m.ball(
        V(0., 0., 0.009),
        V(0.234, 0.238, 0.217),
        24,
        Paint(0x263150, 23, 0),
    );
    m.ball(
        V(0., -0.007, -0.085),
        V(0.202, 0.193, 0.153),
        24,
        Paint(0x10192e, 24, 0),
    );
    let mask = |u: f32, v: f32| {
        V(
            0.204 * v.cos() * u.sin(),
            0.193 * v.sin() - 0.007,
            -0.085 - 0.154 * v.cos() * u.cos(),
        )
    };
    for s in [-1., 1.] {
        let p = mask(0.45 * s, 0.);
        let side = V(0.92, 0., 0.39 * s);
        let front = V(0.39 * s, 0., -0.92);
        m.oval(p, [side * 0.042, Y * 0.074, front * 0.018], 12, INK);
        m.oval(
            p + front * 0.011,
            [side * 0.034, Y * 0.064, front * 0.019],
            18,
            Paint(0xffc56a, 3, 0),
        );
        m.oval(
            p + Y * 0.022 + front * 0.021 - side * (0.006 * s),
            [side * 0.02, Y * 0.027, front * 0.011],
            12,
            BRIGHT,
        );
        m.spine(
            &[
                (mask(0.18 * s, 0.46), 0.004),
                (mask(0.46 * s, 0.53), 0.015),
                (mask(0.70 * s, 0.62), 0.013),
                (mask(0.91 * s, 0.6), 0.002),
            ],
            6,
            EDGE,
        );
        for j in 0..3 {
            let q = mask((0.63 + 0.153 * j as f32) * s, -0.35 + j as f32 * 0.036);
            m.line(
                q - Y * 0.016 + side * (s * 0.006),
                q + Y * 0.016 - side * (s * 0.006),
                0.005,
                LACQUER,
            );
        }
        let locks = m.mark();
        for k in 0..5 {
            let a = k as f32;
            let p = V(
                s * (0.154 - 0.016 * (a - 2.).powi(2)),
                0.146,
                -0.08 + a * 0.046,
            );
            let q = V(
                s * (0.201 + 0.026 * (0.8 * a).sin()),
                0.025,
                -0.104 + a * 0.059,
            );
            let h = q + V(0.006 * s, -0.134, a * 0.009);
            let tip = h + V(
                (0.068 - 0.012 * a) * s,
                -0.055 + a * 0.023,
                0.064 + a * 0.016,
            );
            m.spine(
                &[
                    (p, 0.027),
                    (q, 0.052),
                    (h, 0.041),
                    (h.blend(tip, 0.59) - Y * 0.016, 0.019),
                    (tip, 0.001),
                ],
                10,
                if k % 2 == 1 {
                    NAVY
                } else {
                    Paint(0x25385e, 23, 0)
                },
            );
            if k == 0 {
                m.spine(
                    &[
                        (q + V(0.013 * s, 0.026, -0.038), 0.006),
                        (h - Z * 0.042, 0.005),
                        (tip, 0.001),
                    ],
                    4,
                    JADE,
                );
            }
        }
        for k in 0..3 {
            let p = V(
                (0.023 + 0.067 * k as f32) * s,
                0.112,
                0.139 - 0.02 * k as f32,
            );
            let mid = p + V(0.017 * s, -0.119, 0.047);
            m.spine(
                &[
                    (p, 0.042),
                    (mid, 0.062),
                    (mid + V(0.022 * s, -0.088, 0.), 0.048),
                    (mid + V(0.067 * s, -0.154, 0.029), 0.002),
                ],
                9,
                if k % 2 == 0 {
                    NAVY
                } else {
                    Paint(0x17284a, 23, 0)
                },
            );
        }
        m.bend(locks, |p| {
            let u = ((0.079 - p.1) / 0.221).clamp(0., 1.);
            u * u * (3. - 2. * u)
        });
        let ear = V(0.212 * s, -0.035, 0.018);
        m.ring(ear, X * 0.056, Y * 0.064, 0.011, 12, BRASS);
        m.jewel(
            ear + X * (0.023 * s) - Y * 0.075,
            X * 0.021,
            Y * 0.046,
            -Z * 0.021,
            JADE,
        );
    }
    m.jewel(mask(0., 0.52), X * 0.029, Y * 0.048, -Z * 0.019, BRASS);
    m.jewel(
        mask(0., 0.52) - Z * 0.014,
        X * 0.012,
        Y * 0.03,
        -Z * 0.01,
        GEM,
    );
}

fn plume(m: &mut Form, base: V, tip: V, span: f32, shade: Paint) {
    let path = |t: f32| {
        curve(
            base,
            base.blend(tip, 0.52) + V(0.025, 0.083, -0.078),
            tip,
            t,
        )
    };
    let side = V(-0.33, 0.85, -0.26).unit();
    let start = m.mark();
    for s in [-1., 1.] {
        for i in 0..7 {
            let a = i as f32 / 7.;
            let b = a + 1. / 7.;
            m.sheet(
                [2, 2],
                |u, v| {
                    let t = a + (b - a) * v;
                    let w = (0.024 + (t * PI).sin().max(0.).powf(0.68)) * span;
                    let lean = 0.119 * u * (1. - t);
                    path(t + lean) + side * (u * s * w * (0.85 + 0.15 * v)) - Y * (u * u * 0.014)
                },
                if i == 5 { BRASS } else { shade },
            );
        }
    }
    m.stroke(&samples(10, path), 0.005, 5, EDGE);
    m.bend(start, |p| {
        0.73 * ((p - base).length() / (tip - base).length()).powi(2)
    });
}

pub(super) fn hat(m: &mut Form) {
    let at = |t: f32, r: f32, h: f32| {
        let fold = 0.016 * (t * 3. + 0.43).cos() - 0.027 * t.sin();
        V(r * t.cos(), h + fold * (r / 0.48).powi(2), r * t.sin())
    };
    let levels = [
        (0.036, 0.144),
        (0.21, 0.149),
        (0.335, 0.116),
        (0.459, 0.096),
        (0.483, 0.112),
        (0.463, 0.129),
        (0.304, 0.191),
        (0.168, 0.276),
        (0.071, 0.303),
        (0.029, 0.31),
    ];
    m.rings(
        48,
        levels.len(),
        |i, t| at(t, levels[i].0, levels[i].1),
        LACQUER,
        true,
    );
    for (r, h, thickness, c) in [
        (0.47, 0.128, 0.013, EDGE),
        (0.469, 0.104, 0.013, DARK),
        (0.481, 0.113, 0.008, BRASS),
        (0.41, 0.15, 0.006, BRASS),
        (0.24, 0.236, 0.008, WINE),
        (0.162, 0.282, 0.011, BRASS),
    ] {
        m.stroke(&samples(48, |u| at(u * TAU, r, h)), thickness, 5, c);
    }
    for i in 0..32 {
        let t = TAU * i as f32 / 32.;
        let rich = i % 4 == 0;
        m.stroke(
            &[
                at(t, 0.451, 0.135),
                at(t, 0.304, 0.194),
                at(t, 0.168, 0.278),
                at(t, 0.067, 0.307),
            ],
            if rich { 0.006 } else { 0.003 },
            4,
            if rich { BRASS } else { WINE },
        );
        m.line(at(t, 0.46, 0.096), at(t, 0.219, 0.14), 0.005, BRASS);
        if rich {
            let p = at(t, 0.346, 0.179);
            let d = V(t.cos(), 0., t.sin());
            m.jewel(
                p,
                Y.cross(d) * 0.027,
                (d - Y * 0.42) * 0.059,
                Y * 0.012,
                EDGE,
            );
        }
    }
    m.lathe(
        V::default(),
        &[
            (0.284, 0.124, 0.124),
            (0.307, 0.136, 0.136),
            (0.329, 0.080, 0.080),
            (0.35, 0.075, 0.075),
        ],
        16,
        INK,
    );
    m.ring(Y * 0.312, X * 0.118, Z * 0.118, 0.009, 20, BRASS);
    m.ball(Y * 0.35, V(0.067, 0.049, 0.067), 12, BRASS);
    m.jewel(Y * 0.41, X * 0.039, Y * 0.058, Z * 0.042, JADE);
    crest(m);
    let knot = V(-0.139, 0.274, 0.036);
    plume(
        m,
        knot + Z * 0.024,
        knot + V(-0.185, 0.285, 0.433),
        0.064,
        INK,
    );
    plume(m, knot, knot + V(-0.348, 0.249, 0.437), 0.078, LINEN);
    plume(
        m,
        knot - X * 0.023,
        knot + V(-0.381, 0.146, 0.249),
        0.068,
        JADE,
    );
    for i in 0..3 {
        let p = knot + V(-(i as f32) * 0.029, 0.024, 0.019 * i as f32);
        m.ball(p, V(0.031, 0.03, 0.03), 8, if i == 1 { GEM } else { BRASS });
    }
    for s in [-1., 1.] {
        let p = V(s * 0.367, 0.135, -0.081);
        let end = p + V(0.007 * s, -0.225, 0.054);
        let start = m.mark();
        m.line(p, end, 0.007, WINE);
        m.ball(end, V(0.032, 0.036, 0.032), 9, BRASS);
        m.ball(end - Y * 0.039, V(0.019, 0.026, 0.019), 8, GEM);
        m.spine(
            &[
                (end - Y * 0.055, 0.012),
                (end - Y * 0.087, 0.026),
                (end - Y * 0.149 + Z * 0.022, 0.033),
            ],
            8,
            SILK,
        );
        m.bend(start, |q| ((p.1 - q.1) / 0.365).powi(2));
    }
}

fn crest(m: &mut Form) {
    let o = V(0., 0.242, -0.333);
    let up = (Y + Z * 0.38).unit();
    let out = up.cross(X);
    for s in [-1., 1.] {
        let x = X * s;
        for (i, end) in [
            V(0.205, 0.396, -0.211),
            V(0.288, 0.33, -0.266),
            V(0.316, 0.254, -0.314),
        ]
        .into_iter()
        .enumerate()
        {
            let path = |t: f32| {
                curve(
                    o + x * 0.012 - Y * (0.014 * i as f32),
                    o + x * 0.152 - Y * (0.042 + 0.011 * i as f32) - Z * 0.064,
                    V(s * end.0, end.1, end.2),
                    t,
                )
            };
            m.rings(
                8,
                9,
                |j, a| {
                    let t = j as f32 / 8.;
                    let along = (path(t + 0.002) - path(t - 0.002)).unit();
                    let axis = out.cross(along);
                    let r = (0.23 * (1. - t) + 0.02 + (PI * t).sin().max(0.)) * 0.026;
                    path(t) + axis * (a.cos() * r) + out * (a.sin() * r * 0.43)
                },
                if i == 1 { LINEN } else { BRASS },
                true,
            );
        }
    }
    m.oval(o, [X * 0.086, up * 0.089, out * 0.041], 14, INK);
    m.ring(o + out * 0.023, X * 0.077, up * 0.077, 0.012, 18, EDGE);
    m.jewel(o + out * 0.041, X * 0.046, up * 0.073, out * 0.018, BRASS);
    m.jewel(o + out * 0.055, X * 0.025, up * 0.042, out * 0.016, GEM);
}
