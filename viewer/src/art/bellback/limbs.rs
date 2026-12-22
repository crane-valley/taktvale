use super::*;

pub(super) fn upper(m: &mut Form) {
    band(m, V::default(), Y * 1.143, 0.24, PITCH);
    band(m, Y * 0.081, Y * 0.479, 0.398, COPPER);
    m.lathe(
        V::default(),
        &[
            (0.231, 0.403, 0.408),
            (0.331, 0.47, 0.458),
            (0.726, 0.42, 0.413),
            (0.936, 0.288, 0.301),
            (1.165, 0.268, 0.239),
        ],
        16,
        VERDIGRIS,
    );
    for (h, r) in [(0.332, 0.464), (0.428, 0.472), (0.82, 0.378)] {
        m.ring(Y * h, X * r, Z * r, 0.031, 16, BRASS);
    }
    for i in 0..5 {
        let (s, c) = (i as f32 * TAU / 5.).sin_cos();
        let axis = X * s + Z * c;
        let cross = Y.cross(axis);
        m.jewel(
            axis * 0.429 + Y * 0.613,
            cross * 0.107,
            Y * 0.162 - axis * 0.026,
            axis * 0.037,
            PLATE,
        );
    }
}

pub(super) fn shin(m: &mut Form) {
    let p = V::default();
    m.ball(p, V(0.406, 0.397, 0.444), 14, PLATE);
    m.lathe(
        p,
        &[
            (0., 0.249, 0.28),
            (0.487, 0.26, 0.249),
            (1.37, 0.18, 0.18),
            (1.718, 0.16, 0.168),
        ],
        14,
        PITCH,
    );
    // Three shingled plates follow the round knee as a single rigid piece.
    for layer in 0..3 {
        let h = layer as f32;
        let plate = |u: f32, v: f32| {
            let a = (u - 0.5) * 3.94;
            let lip = (PI * u).sin().max(0.);
            let t = 0.51 + 0.419 * h + v * (0.434 + 0.196 * lip);
            let r = 0.465 + 0.022 * v + 0.013 * h;
            V(
                a.sin() * t.sin() * r,
                -r * t.cos(),
                -0.91 * a.cos() * t.sin() * r,
            )
        };
        m.sheet(
            [14, 4],
            plate,
            if layer % 2 == 0 { JADE_BLUE } else { VERDIGRIS },
        );
        cord(
            m,
            |t| plate(t, 1.),
            0.022,
            14,
            if layer == 2 { EDGE } else { BRASS },
        );
    }
    let knee = -Z * 0.396;
    band(m, knee + Z * 0.067, knee - Z * 0.068, 0.271, BRASS);
    m.ring(knee - Z * 0.071, X * 0.215, Y * 0.215, 0.023, 16, EDGE);
    m.ball(knee - Z * 0.079, V(0.178, 0.178, 0.064), 12, RED);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.;
        let u = X * a.sin() + Y * a.cos();
        m.jewel(
            knee + u * 0.284 - Z * 0.042,
            u * 0.084,
            u.cross(Z) * 0.064,
            Z * 0.047,
            if i % 2 == 0 { EDGE } else { BRASS },
        );
    }
    m.jewel(knee - Z * 0.15, X * 0.097, Y * 0.139, Z * 0.039, GEM);
    m.lathe(
        p,
        &[
            (0.285, 0.298, 0.272),
            (0.356, 0.391, 0.369),
            (0.51, 0.367, 0.346),
            (1.017, 0.241, 0.264),
            (1.285, 0.219, 0.23),
        ],
        16,
        JADE_BLUE,
    );
    for (h, r) in [(0.387, 0.397), (1.236, 0.231), (1.309, 0.211)] {
        m.ring(Y * h, X * r, Z * (r * 0.954), 0.036, 16, BRASS);
    }
    let mid = V(0., 0.781, -0.302);
    m.jewel(mid, X * 0.229, Y * 0.47 + Z * 0.06, Z * 0.125, BRASS);
    m.jewel(
        mid - Z * 0.076,
        X * 0.158,
        Y * 0.378 + Z * 0.042,
        Z * 0.102,
        VERDIGRIS,
    );
    m.jewel(
        mid - Z * 0.148,
        X * 0.06,
        Y * 0.173 + Z * 0.031,
        Z * 0.059,
        SEAFOAM,
    );
    for s in [-1., 1.] {
        let a = V(0.247 * s, 0.404, -0.14);
        m.spine(
            &[
                (a, 0.156),
                (a + V(0.127 * s, -0.073, -0.159), 0.074),
                (a + V(0.181 * s, -0.375, -0.281), 0.007),
            ],
            9,
            IVORY,
        );
    }
}

pub(super) fn claw(m: &mut Form) {
    let o = V::default();
    m.lathe(
        o,
        &[
            (-0.21, 0.214, 0.23),
            (-0.139, 0.338, 0.364),
            (0.062, 0.325, 0.349),
            (0.215, 0.174, 0.221),
        ],
        16,
        PITCH,
    );
    m.ring(Y * 0.073, X * 0.322, Z * 0.348, 0.029, 18, COPPER);
    m.lathe(
        o,
        &[
            (0.09, 0.311, 0.328),
            (0.176, 0.229, 0.255),
            (0.302, 0.191, 0.192),
        ],
        14,
        PLATE,
    );
    m.ring(Y * 0.188, X * 0.235, Z * 0.251, 0.033, 16, BRASS);
    for k in -1..=1 {
        let q = V(k as f32 * 0.191, -0.048, -0.176);
        let d = V(k as f32 * 0.389, 0., -1.);
        let end = q + d * (0.462 - 0.079 * (k as f32).abs()) - Y * 0.151;
        m.ball(q, V(0.157, 0.161, 0.219), 10, JADE_BLUE);
        m.spine(
            &[
                (q + d * 0.033, 0.13),
                (q + d * 0.168 + Y * 0.018, 0.138),
                (q.blend(end, 0.76) + Y * 0.076, 0.087),
                (end, 0.006),
            ],
            10,
            IVORY,
        );
        band(m, q + d * 0.11, q + d * 0.218, 0.169, BRASS);
    }
}
