use super::*;

pub(super) fn head(m: &mut Form) {
    m.ball(V(0., 0.03, 0.139), V(1.02, 0.87, 0.91), 30, JADE_BLUE);
    m.ball(V(0., 0.07, -0.29), V(0.918, 0.692, 0.661), 28, PITCH);
    m.ball(V(0., 0.515, -0.22), V(0.862, 0.491, 0.632), 24, VERDIGRIS);
    let brow = V(0., 0.616, -0.781);
    m.oval(
        brow,
        [X * 0.46, Y * 0.405 + Z * 0.114, Z * 0.184],
        16,
        BRASS,
    );
    let crest = brow - Z * 0.163;
    m.oval(
        crest,
        [X * 0.363, Y * 0.352 + Z * 0.1, Z * 0.107],
        18,
        PLATE,
    );
    m.ring(
        crest - Z * 0.066,
        X * 0.294,
        Y * 0.292 + Z * 0.079,
        0.022,
        20,
        EDGE,
    );
    m.jewel(
        crest - Z * 0.103,
        X * 0.209,
        Y * 0.319 + Z * 0.127,
        Z * 0.061,
        BRASS,
    );
    m.jewel(
        crest - Z * 0.133,
        X * 0.133,
        Y * 0.23 + Z * 0.076,
        Z * 0.074,
        GEM,
    );
    m.jewel(
        crest - Z * 0.206,
        X * 0.042,
        Y * 0.114 + Z * 0.041,
        Z * 0.014,
        Paint(0xffffff, 3, 3),
    );
    m.jewel(
        crest + Y * 0.357 + Z * 0.093,
        X * 0.13,
        Y * 0.315 + Z * 0.053,
        Z * 0.071,
        BRASS,
    );
    let snout = V(0., -0.112, -0.967);
    m.ball(snout + Z * 0.043, V(0.52, 0.248, 0.279), 20, RED);
    m.ball(
        snout + V(0., 0.108, -0.056),
        V(0.324, 0.203, 0.226),
        18,
        PLATE,
    );
    m.jewel(
        snout + V(0., 0.09, -0.283),
        X * 0.075,
        Y * 0.138,
        Z * 0.046,
        BRASS,
    );
    let incisor = snout - Y * 0.139 - Z * 0.19;
    m.spine(
        &[
            (incisor, 0.063),
            (incisor - Y * 0.08, 0.055),
            (incisor - Y * 0.14 + Z * 0.017, 0.006),
        ],
        10,
        IVORY,
    );
    for s in [-1., 1.] {
        let x = X * s;
        let nostril = snout + x * 0.153 + Y * 0.137 - Z * 0.236;
        let side = x * 0.9 + Z * 0.38;
        let up = Y * 0.87 + side * 0.27;
        m.oval(nostril, [side * 0.086, up * 0.061, Z * 0.039], 12, PITCH);
        m.ring(
            nostril - Z * 0.014,
            side * 0.083,
            up * 0.066,
            0.013,
            14,
            BRASS,
        );
        m.spine(
            &[
                (snout + x * 0.012 - Z * 0.215, 0.044),
                (snout + x * 0.227 - Y * 0.053 - Z * 0.197, 0.079),
                (snout + x * 0.42 - Y * 0.019 - Z * 0.106, 0.126),
                (snout + x * 0.618 + Z * 0.048 + Y * 0.04, 0.106),
                (snout + x * 0.681 + Y * 0.117 + Z * 0.115, 0.015),
            ],
            12,
            IVORY,
        );
        let p = snout + x * 0.386 - Y * 0.108 - Z * 0.083;
        m.spine(
            &[
                (p, 0.116),
                (p - Y * 0.13 - Z * 0.034, 0.092),
                (p - Y * 0.248 - Z * 0.04 - x * 0.019, 0.051),
                (p - Y * 0.394 - x * 0.056, 0.004),
            ],
            12,
            IVORY,
        );
        for j in 1..=2 {
            let t = snout - Y * 0.139 + x * (0.117 * j as f32) - Z * (0.186 - 0.012 * j as f32);
            m.spine(
                &[
                    (t, 0.066),
                    (t - Y * 0.077, 0.056),
                    (t - Y * 0.136 + Z * 0.019, 0.006),
                ],
                8,
                IVORY,
            );
        }
    }
}

pub(super) fn jaw(m: &mut Form) {
    m.ball(V(0., -0.126, -0.207), V(0.578, 0.232, 0.493), 20, RED);
    m.ball(
        V(0., -0.024, -0.282),
        V(0.482, 0.113, 0.361),
        18,
        Paint(0x5e172a, 24, 0),
    );
    m.oval(
        V(0., -0.068, -0.432),
        [X * 0.302, Y * 0.083, Z * 0.224],
        14,
        Paint(0xf67751, 24, 0),
    );
    m.ring(
        V(0., -0.121, -0.183),
        X * 0.569,
        Z * 0.518,
        0.032,
        24,
        BRASS,
    );
    m.jewel(V(0., -0.208, -0.679), X * 0.18, Y * 0.185, Z * 0.052, EDGE);
    m.jewel(V(0., -0.211, -0.729), X * 0.084, Y * 0.114, Z * 0.032, JADE);
    for s in [-1., 1.] {
        let p = X * (s * 0.462) - Y * 0.109 - Z * 0.41;
        m.spine(
            &[
                (p, 0.098),
                (p + X * (0.118 * s) + Y * 0.071 - Z * 0.063, 0.108),
                (p + X * (0.175 * s) + Y * 0.163 - Z * 0.161, 0.07),
                (p + X * (0.189 * s) + Y * 0.327 - Z * 0.225, 0.012),
            ],
            12,
            IVORY,
        );
    }
    mane::beard(m);
}

pub(super) fn flank(m: &mut Form) {
    let p = V(0.444, 0.189, -0.839);
    let across = V(0.878, 0.058, 0.474).unit();
    let up = V(-0.05, 0.998, -0.01);
    let out = up.cross(across).unit();
    let tilt = across + Y * 0.317;
    m.oval(p, [tilt * 0.418, up * 0.291, out * 0.192], 24, INK);
    let eye = p + out * 0.118;
    m.oval(eye, [tilt * 0.346, up * 0.225, out * 0.122], 24, COPPER);
    let lens = eye + out * 0.048;
    m.oval(lens, [tilt * 0.310, up * 0.194, out * 0.127], 24, GEM);
    let iris = lens + out * 0.106 - across * 0.109 - up * 0.026;
    m.oval(iris, [across * 0.130, up * 0.159, out * 0.038], 18, PITCH);
    m.oval(
        iris + out * 0.021,
        [across * 0.107, up * 0.135, out * 0.025],
        18,
        BRASS,
    );
    m.oval(
        iris + out * 0.033,
        [across * 0.083, up * 0.135, out * 0.025],
        18,
        INK,
    );
    m.oval(
        iris + out * 0.047,
        [across * 0.038, up * 0.123, out * 0.016],
        14,
        PITCH,
    );
    m.oval(
        iris + out * 0.056 + up * 0.054 - across * 0.041,
        [across * 0.03, up * 0.037, out * 0.019],
        12,
        BRIGHT,
    );
    m.ball(
        iris + out * 0.049 - up * 0.072 + across * 0.048,
        V(0.015, 0.015, 0.015),
        8,
        GEM,
    );
    let rim = |t: f32| lens + tilt * (0.328 * t.cos()) + up * (0.217 * t.sin()) + out * 0.005;
    cord(m, |u| rim(PI * (1.10 + 0.84 * u)), 0.019, 14, EDGE);
    mane::brows(m);
    mane::mane(m);
    let ear = V(0.814, 0.275, 0.075);
    let tip = ear + V(0.762, 0.503, 0.31);
    let axis = (tip - ear).unit();
    m.oval(
        ear.blend(tip, 0.32),
        [axis * 0.491, V(-0.124, 0.241, 0.047), -Z * 0.117],
        16,
        JADE_BLUE,
    );
    m.jewel(
        ear.blend(tip, 0.41) - Z * 0.098,
        axis * 0.491,
        V(-0.1, 0.186, 0.),
        Z * 0.086,
        RED,
    );
    m.jewel(
        ear.blend(tip, 0.435) - Z * 0.147,
        axis * 0.328,
        V(-0.054, 0.096, 0.),
        Z * 0.092,
        COPPER,
    );
    let hinge = V(0.847, 0.041, -0.394);
    let patch = V(0.759, -0.132, -0.61);
    m.oval(
        patch,
        [across * 0.276, Y * 0.398, out * 0.22],
        16,
        VERDIGRIS,
    );
    for i in 0..3 {
        let v = i as f32;
        let a = patch + Y * (0.117 - v * 0.116) + out * 0.221;
        m.jewel(
            a,
            across * (0.143 - v * 0.027) - Y * 0.06,
            Y * 0.051,
            out * 0.02,
            if i == 0 { EDGE } else { BRASS },
        );
    }
    let clasp = hinge + V(0.154, -0.192, -0.003);
    m.oval(clasp, [across * 0.21, Y * 0.209, out * 0.18], 16, BRASS);
    m.ring(
        clasp + out * 0.148,
        across * 0.143,
        Y * 0.143,
        0.024,
        14,
        EDGE,
    );
    m.jewel(
        clasp + out * 0.178,
        Y * 0.123,
        across * 0.099,
        out * 0.073,
        GEM,
    );
    let start = m.mark();
    fringe(m, clasp + X * 0.057, 0.787);
    mane::whiskers(m);
    m.bend(start, |p| ((-p.1).max(p.0 - 0.643)).max(0.).powi(2));
}

pub(super) fn antler(m: &mut Form) {
    let arc = |t: f32| {
        curve(
            V::default(),
            V(1.546, 0.367, 0.629),
            V(1.253, 1.931, -0.035),
            t,
        )
    };
    m.spine(
        &(0..=19)
            .map(|i| {
                let t = i as f32 / 19.;
                (arc(t), 0.25 * (1. - t).powf(0.735) + 0.009)
            })
            .collect::<Vec<_>>(),
        16,
        IVORY,
    );
    let tine = |t: f32| 0.25 * (1. - t).powf(0.735) + 0.012;
    for (t, u, shade) in [(0.813, 0.92, COPPER), (0.898, 1., BRASS)] {
        m.spine(
            &(0..=6)
                .map(|i| {
                    let v = t + (u - t) * i as f32 / 6.;
                    (arc(v), tine(v) + 0.004)
                })
                .collect::<Vec<_>>(),
            16,
            shade,
        );
    }
    for t in [0.822, 0.894] {
        band(m, arc(t), arc(t + 0.017), tine(t) + 0.019, EDGE);
    }
    for (t, r) in [
        (0.021, 0.277),
        (0.107, 0.254),
        (0.191, 0.235),
        (0.385, 0.199),
        (0.718, 0.117),
    ] {
        band(m, arc(t), arc(t + 0.064), r, BRASS);
        band(
            m,
            arc(t + 0.021),
            arc(t + 0.043),
            r * 1.057,
            if t < 0.2 { PLATE } else { COPPER },
        );
    }
    let p = arc(0.29);
    m.spine(
        &[
            (p, 0.166),
            (p + V(0.076, 0.392, -0.062), 0.137),
            (p + V(0.227, 0.689, -0.29), 0.091),
            (p + V(0.051, 1.04, -0.573), 0.006),
        ],
        12,
        IVORY,
    );
    let q = arc(0.534);
    m.spine(
        &[
            (q, 0.148),
            (q + V(0.373, 0.138, -0.093), 0.123),
            (q + V(0.602, 0.302, -0.14), 0.068),
            (q + V(0.771, 0.657, -0.251), 0.006),
        ],
        12,
        IVORY,
    );
    let end = arc(0.797);
    m.spine(
        &[
            (end, 0.081),
            (end + V(-0.146, 0.188, -0.049), 0.064),
            (end + V(-0.394, 0.329, -0.111), 0.004),
        ],
        10,
        BRASS,
    );
    let charm = q + V(0.378, 0.146, -0.091);
    m.ring(charm, Y * 0.126, Z * 0.127, 0.034, 14, BRASS);
    let begin = m.mark();
    m.line(charm, charm - Y * 0.321, 0.02, RED);
    m.jewel(charm - Y * 0.403, X * 0.094, Y * 0.174, Z * 0.082, BRASS);
    m.jewel(
        charm - Y * 0.406 - Z * 0.069,
        X * 0.045,
        Y * 0.091,
        Z * 0.038,
        GEM,
    );
    m.bend(begin, |p| ((charm.1 - p.1) * 1.625).max(0.).powi(2));
}
