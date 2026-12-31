use super::*;

pub(super) fn body(m: &mut Form) {
    let p = V::default();
    m.ball(p - Y * 0.047, V(1.932, 1.376, 1.91), 36, PLATE);
    m.lathe(
        p,
        &[
            (-0.58, 1.756, 1.756),
            (-0.226, 2.006, 2.006),
            (0.137, 2.035, 2.035),
            (0.406, 1.956, 1.956),
        ],
        48,
        JADE_BLUE,
    );
    m.ring(-Y * 0.41, X * 1.92, Z * 1.92, 0.071, 48, BRASS);
    m.ring(Y * 0.296, X * 1.983, Z * 1.983, 0.039, 48, COPPER);
    for k in 0..12 {
        let a = TAU * k as f32 / 12.;
        let d = X * a.sin() + Z * a.cos();
        let side = Y.cross(d);
        let point = |u: f32, v: f32| {
            let theta = (u - 0.5) * 0.504;
            let radial = d * theta.cos() + side * theta.sin();
            let angle = 0.87 * v + 0.20 * v * v;
            let radius = 2.031 * angle.cos() + (u * PI).sin() * 0.09;
            radial * radius + Y * (0.221 + 1.338 * angle.sin() - 0.075 * (u * PI).sin())
        };
        m.sheet(
            [6, 9],
            point,
            if k % 2 == 0 { VERDIGRIS } else { JADE_BLUE },
        );
        for s in [0., 1.] {
            cord(m, |t| point(s, t), 0.024, 10, BRASS);
        }
        cord(m, |t| point(t, 0.), 0.039, 8, EDGE);
        cord(m, |t| point(0.5, t), 0.029, 12, BRASS);
        for layer in 0..2 {
            let top = 0.65 + 0.165 * layer as f32;
            let scallop = |u: f32, v: f32| {
                let w = u * 0.94 + 0.03;
                let fall = (PI * u).sin().max(0.);
                let h = top + 0.063 * v - (1. - v) * (0.052 + 0.104 * fall);
                point(w, h) + (d + Y * 0.75) * (0.016 + 0.038 * fall * (1. - v))
            };
            m.sheet(
                [10, 4],
                scallop,
                if (layer + k) % 2 == 0 {
                    JADE_BLUE
                } else {
                    VERDIGRIS
                },
            );
            cord(
                m,
                |t| scallop(t, 0.),
                0.019,
                10,
                if layer == 0 { SEAFOAM } else { EDGE },
            );
        }
        let guard = point(0.5, 0.106) + d * 0.023;
        let axis = Y - d * 0.069;
        m.jewel(guard, side * 0.285, axis * 0.336, d * 0.107, BRASS);
        m.jewel(
            guard + d * 0.074,
            side * 0.206,
            axis * 0.26,
            d * 0.091,
            PLATE,
        );
        m.jewel(
            guard + d * 0.143,
            side * 0.075,
            axis * 0.154,
            d * 0.041,
            GEM,
        );
        for s in [-1., 1.] {
            let centre = point(0.5 + 0.218 * s, 0.448);
            m.jewel(
                centre,
                side * 0.111,
                Y * 0.248 - d * 0.214,
                (Y + d) * 0.044,
                SEAFOAM,
            );
        }
        let flap = |u: f32, t: f32| {
            let q = point(u, 0.);
            q + d * ((u * PI).sin() * 0.054 - t * t * 0.188)
                - Y * (t * (0.495 + 0.185 * (PI * u).sin()))
        };
        m.sheet([6, 3], flap, if k % 2 == 0 { JADE_BLUE } else { VERDIGRIS });
        cord(m, |t| flap(t, 1.), 0.028, 8, COPPER);
    }
    m.lathe(
        p,
        &[
            (1.164, 1.16, 1.16),
            (1.233, 1.356, 1.356),
            (1.387, 1.26, 1.26),
            (1.469, 1.39, 1.39),
            (1.545, 1.37, 1.37),
        ],
        36,
        RED,
    );
    m.ring(Y * 1.252, X * 1.355, Z * 1.355, 0.048, 36, BRASS);
    m.ring(Y * 1.498, X * 1.374, Z * 1.374, 0.051, 36, EDGE);
    for s in [-1., 1.] {
        let rope = |t: f32, j: f32| {
            let angle = 0.462 + t * 2.211;
            let wave = t * TAU * 9. + PI * j;
            let y = 0.884 - 0.236 * (t * PI * 2.).sin().abs();
            let h = ((y - 0.169) / 1.338).asin();
            let r = 2.031 * h.cos() + 0.154 + 0.077 * wave.cos();
            V(s * r * angle.sin(), y + 0.077 * wave.sin(), r * angle.cos())
        };
        cord(m, |t| rope(t, 0.), 0.085, 89, ROPE);
        cord(m, |t| rope(t, 1.), 0.081, 89, LINEN);
        for end in [0., 1.] {
            let q = rope(end, 0.).blend(rope(end, 1.), 0.5);
            m.ball(q, V(0.176, 0.17, 0.174), 10, BRASS);
            m.jewel(q + q.unit() * 0.147, X * 0.073, Y * 0.089, Z * 0.053, JADE);
        }
        for i in 0..3 {
            let v = i as f32 * 0.281 + 0.201;
            let q = rope(v, 0.).blend(rope(v, 1.), 0.5);
            let start = m.mark();
            let out = V(q.0, 0., q.2).unit();
            let fold = |u: f32, t: f32| {
                q + out * (0.083 + 0.161 * t) + Y.cross(out) * ((u - 0.5) * 0.19) - Y * (t * 0.519)
            };
            m.sheet([2, 4], fold, LINEN);
            cord(m, |u| fold(u, 0.796), 0.024, 4, RED);
            m.bend(start, |p| ((p.1 - q.1) * 1.7).powi(2));
        }
    }
}

pub(super) fn bell(m: &mut Form) {
    let o = V::default();
    m.lathe(
        o,
        &[
            (0., 0.855, 0.855),
            (0.094, 0.948, 0.948),
            (0.183, 0.929, 0.929),
            (0.252, 0.817, 0.817),
            (0.436, 0.751, 0.751),
            (1.05, 0.71, 0.71),
            (1.27, 0.666, 0.666),
            (1.434, 0.5, 0.5),
            (1.53, 0.16, 0.16),
        ],
        40,
        RED,
    );
    for (h, r, t, c) in [
        (0.011, 0.869, 0.057, COPPER),
        (0.09, 0.936, 0.064, BRASS),
        (0.232, 0.841, 0.041, EDGE),
        (0.35, 0.776, 0.024, BRASS),
        (1.021, 0.703, 0.037, BRASS),
        (1.227, 0.679, 0.071, BRASS),
        (1.291, 0.64, 0.02, EDGE),
    ] {
        m.ring(Y * h, X * r, Z * r, t, 48, c);
    }
    for i in 0..10 {
        let t = TAU * i as f32 / 10.;
        let d = V(t.cos(), 0., t.sin());
        let across = Y.cross(d);
        let p = d * 0.739 + Y * 0.668;
        m.jewel(p, across * 0.184, Y * 0.307 - d * 0.019, d * 0.057, BRASS);
        m.jewel(
            p + d * 0.056,
            across * 0.126,
            Y * 0.216 - d * 0.016,
            d * 0.021,
            INK,
        );
        m.jewel(
            p + d * 0.074,
            across * 0.052,
            Y * 0.139 - d * 0.012,
            d * 0.019,
            GEM,
        );
        for s in [-1., 1.] {
            let ray = (d + across * (s * 0.279)).unit();
            m.line(
                ray * 0.79 + Y * 0.314,
                ray * 0.703 + Y * 1.209,
                0.026,
                BRASS,
            );
        }
        m.ball(d * 0.7 + Y * 1.128, V(0.052, 0.056, 0.049), 8, EDGE);
    }
    m.rings(
        40,
        5,
        |i, t| {
            let (r, y) = [
                (0.27, 1.29),
                (0.87, 1.324),
                (1.03, 1.394),
                (0.63, 1.481),
                (0.194, 1.701),
            ][i];
            V(t.cos() * r, y + 0.117 * r * r * (t * 4.).cos(), t.sin() * r)
        },
        JADE_BLUE,
        true,
    );
    cord(
        m,
        |t| {
            let a = t * TAU;
            V(
                a.cos() * 1.022,
                1.401 + 0.124 * (a * 4.).cos(),
                a.sin() * 1.022,
            )
        },
        0.037,
        56,
        BRASS,
    );
    m.lathe(
        o,
        &[
            (1.584, 0.403, 0.403),
            (1.689, 0.311, 0.311),
            (1.76, 0.345, 0.345),
            (1.825, 0.14, 0.14),
        ],
        24,
        BRASS,
    );
    for dir in [X, -X, Z, -Z] {
        let tip = dir * 1.018 + Y * 1.507;
        let side = Y.cross(dir);
        m.spine(
            &[
                (tip - dir * 0.34 + Y * 0.011, 0.054),
                (tip, 0.085),
                (tip + dir * 0.118 + Y * 0.083, 0.061),
                (tip + dir * 0.177 + Y * 0.25, 0.008),
            ],
            10,
            BRASS,
        );
        let start = m.mark();
        let knot = tip - Y * 0.225;
        m.line(tip, knot, 0.015, RED);
        m.ring(knot + Y * 0.052, side * 0.05, Y * 0.061, 0.016, 12, EDGE);
        m.lathe(
            knot,
            &[
                (-0.217, 0.139, 0.139),
                (-0.176, 0.143, 0.143),
                (-0.136, 0.103, 0.103),
                (-0.04, 0.088, 0.088),
                (0., 0.034, 0.034),
            ],
            12,
            BRASS,
        );
        m.ring(knot - Y * 0.192, X * 0.138, Z * 0.138, 0.017, 12, EDGE);
        m.jewel(knot - Y * 0.247, Y * 0.07, side * 0.044, dir * 0.044, GEM);
        m.bend(start, |p| ((tip.1 - p.1) / 0.625).powi(2));
    }
    m.ring(Y * 1.921, X * 0.248, Y * 0.253, 0.056, 20, BRASS);
    m.jewel(Y * 1.94, X * 0.109, Y * 0.181, Z * 0.109, GEM);
}

pub(super) fn flag(m: &mut Form) {
    let a = V::default();
    let tip = V(0.895, 2.758, 0.307);
    band(m, a, tip, 0.061, PLATE);
    m.jewel(tip + Y * 0.075, X * 0.119, Y * 0.304, Z * 0.11, BRASS);
    m.ball(tip - Y * 0.138, V(0.103, 0.107, 0.107), 10, BRASS);
    let start = m.mark();
    let point = |t: f32, v: f32| {
        let across = 0.32 * t + 0.15 * (t * 3.4 * PI - 1.2 * v).sin();
        let hem = 0.497 * t - 0.25 * v.sin() + 0.269 * (t * PI * 1.8).sin();
        let h = 0.892 * v * (1. - 0.577 * t);
        let notch = 0.405 * (1. - (2. * v - 1.).abs()) * t.powi(6);
        tip + V(
            across - 0.31 * v + 0.50 * t,
            hem - h - 0.124,
            2.237 * t - notch,
        )
    };
    m.sheet([24, 8], point, Paint(0xbd3525, 23, 0));
    for s in [-1., 1.] {
        for (x, w, h, paint) in [(0.52, 0.072, 0.30, LINEN), (0.698, 0.041, 0.224, EDGE)] {
            m.sheet(
                [6, 2],
                |u, v| {
                    let d = u * 2. - 1.;
                    point(x + w * d, 0.5 + h * (2. * v - 1.) * (1. - 0.98 * d.abs()))
                        + X * (s * 0.018)
                },
                paint,
            );
        }
        for (width, height, offset, finish) in
            [(0.117, 0.357, 0.012, LINEN), (0.078, 0.252, 0.021, BRASS)]
        {
            m.sheet(
                [12, 4],
                |u, v| {
                    let d = u * 2. - 1.;
                    let h = (1. - 0.98 * d.abs()) * (2. * v - 1.);
                    point(0.224 + d * width, 0.504 + h * height) + X * (s * offset)
                },
                finish,
            );
        }
    }
    for v in [0., 1.] {
        cord(m, |u| point(u, v), 0.023, 24, BRASS);
        cord(m, |u| point(u, 0.174 + 0.66 * v), 0.014, 24, LINEN);
    }
    m.bend(start, |p| ((p.2 - 0.307).max(0.) / 2.237).powi(2));
}

pub(super) fn tail(m: &mut Form) {
    let spine = |t: f32| V(0., 0.15 + 0.584 * t * t - 0.291 * (t * PI).sin(), 2.323 * t);
    m.spine(
        &(0..=8)
            .map(|i| {
                let f = i as f32 / 8.;
                (spine(f), 0.429 - 0.294 * f)
            })
            .collect::<Vec<_>>(),
        16,
        PLATE,
    );
    for i in 0..5 {
        let t = i as f32 * 0.178;
        let r = 0.564 - 0.328 * t;
        let p = spine(t);
        m.ball(
            p,
            V(r, r * 0.871, r * 1.171),
            14,
            if i % 2 == 1 { JADE_BLUE } else { VERDIGRIS },
        );
        m.ring(p, X * r, Y * (0.872 * r), 0.037, 18, BRASS);
        let d = p + Y * (r * 0.704);
        m.spine(
            &[
                (d, 0.151),
                (d + Y * 0.258 + Z * 0.111, 0.091),
                (d + V(0., 0.399, 0.376), 0.008),
            ],
            10,
            IVORY,
        );
    }
    let end = spine(1.);
    m.ball(end, V(0.252, 0.244, 0.251), 12, BRASS);
    m.jewel(end + Z * 0.192, X * 0.242, Y * 0.217, Z * 0.338, GEM);
    m.bend(0, |p| (p.2.max(0.) / 2.42).powi(2));
}
