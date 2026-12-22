use super::*;

const RUST: Paint = wool(0xb53c1d);
const COPPER: Paint = wool(0xf46b22);
const GINGER: Paint = wool(0xff963d);
const SNOW: Paint = wool(0xffebc6);
const SHADOW: Paint = wool(0xe8bf92);
const SPRUCE: Paint = wool(0x146678);
const FOXGLOVE: Paint = wool(0x51242a);

pub(super) fn design(d: &mut Draft) {
    let origin = X * 0.80 + Z * 0.36;
    let axes = [X, Y, Z];
    let h = origin + V(0., 0.434, 0.238);
    body(d.start("fox_body", origin, axes));
    tail(d.start("fox_tail", origin, axes));
    head(d.start("fox_head", h, axes));
    for (s, name) in [(-1., "ear_l"), (1., "ear_r")] {
        ear(d.start(name, h, axes), s);
    }
}

fn tuft(m: &mut Form, a: V, mid: V, tip: V, w: f32, c: Paint) {
    m.spine(
        &[
            (a, w * 0.65),
            (a.blend(mid, 0.71), w),
            (mid, w * 0.87),
            (mid.blend(tip, 0.57), w * 0.47),
            (tip, 0.0016),
        ],
        8,
        c,
    );
}

fn head(m: &mut Form) {
    m.ball(V(0., 0.019, 0.008), V(0.141, 0.133, 0.139), 20, COPPER);
    m.ball(V(0., -0.035, 0.045), V(0.137, 0.087, 0.114), 18, SNOW);
    for s in [-1., 1.] {
        let x = X * s;
        let c = x * 0.089 + V(0., -0.035, 0.067);
        m.oval(c, [x * 0.066, Y * 0.056, Z * 0.070], 14, SNOW);
        for (i, (dx, y, l)) in [
            (0.199, 0.039, 0.052),
            (0.204, -0.020, 0.063),
            (0.171, -0.079, 0.035),
        ]
        .into_iter()
        .enumerate()
        {
            let start = x * 0.077 + V(0., y * 0.75, 0.03);
            let mid = x * 0.123 + V(0., y - 0.016, 0.033);
            let tip = x * dx + V(0., y + 0.008, -l);
            tuft(
                m,
                start,
                mid,
                tip,
                0.041,
                if i == 0 { GINGER } else { SNOW },
            );
        }
        let u = V(0.843 * s, 0., -0.538);
        let n = V(0.538 * s, 0., 0.843);
        let eye = x * 0.078 + V(0., 0.031, 0.108);
        m.oval(
            eye,
            [u * 0.035, Y * 0.040 + u * 0.005, n * 0.015],
            14,
            FOXGLOVE,
        );
        let orb = eye + n * 0.009;
        m.oval(orb, [u * 0.028, Y * 0.034, n * 0.016], 14, BLACK);
        m.oval(
            orb - Y * 0.014 + n * 0.014,
            [u * 0.021, Y * 0.013, n * 0.005],
            10,
            wool(0x98502a),
        );
        m.oval(
            orb + n * 0.013,
            [u * 0.016, Y * 0.024, n * 0.008],
            10,
            BLACK,
        );
        bead(m, orb + Y * 0.012 + n * 0.020 - X * 0.005, 0.008, LIGHT);
        bead(m, orb - Y * 0.016 + n * 0.019 + u * 0.009, 0.0034, EDGE);
        m.oval(
            eye + Y * 0.050 - n * 0.014,
            [u * 0.024 + Y * 0.004, Y * 0.009, n * 0.007],
            10,
            CREAM,
        );
        let a = c + V(0.007 * s, 0.000, 0.07);
        for j in 0..3 {
            bead(
                m,
                a + X * (j as f32 * 0.010 - 0.009) - Y * (if j == 1 { 0.005 } else { 0. }),
                0.0026,
                RUSSET,
            );
        }
    }
    for i in 0..3 {
        let x = i as f32 - 1.;
        tuft(
            m,
            V(0.045 * x, 0.11, 0.),
            V(0.052 * x, 0.134, 0.021),
            V(0.067 * x + 0.026, 0.174 - 0.02 * x.abs(), -0.03),
            0.021,
            GINGER,
        );
    }
    m.ball(V(0., -0.039, 0.136), V(0.074, 0.047, 0.079), 16, SNOW);
    m.oval(
        V(0., 0.005, 0.138),
        [X * 0.045, Y * 0.031, Z * 0.071 - Y * 0.033],
        14,
        GINGER,
    );
    let nose = V(0., -0.015, 0.208);
    m.lathe(
        nose,
        &[
            (-0.018, 0.009, 0.012),
            (-0.008, 0.024, 0.019),
            (0.008, 0.027, 0.019),
            (0.016, 0.019, 0.014),
        ],
        12,
        BLACK,
    );
    dome(
        m,
        nose + V(-0.008, 0.009, 0.017),
        V(0.007, 0.003, 0.002),
        wool(0xb7a8a0),
    );
    let lip = V(0., -0.053, 0.211);
    m.line(lip, nose - Y * 0.011 + Z * 0.006, 0.0026, FOXGLOVE);
    for s in [-1., 1.] {
        thread(
            m,
            6,
            |u| {
                curve(
                    lip,
                    V(0.033 * s, -0.074, 0.207),
                    V(0.052 * s, -0.05, 0.191),
                    u,
                )
            },
            0.0031,
            FOXGLOVE,
        );
    }
}

fn ear(m: &mut Form, s: f32) {
    let base = V(0.092 * s, 0.083, -0.006);
    let ear = |u: f32| {
        curve(
            base,
            V(0.144 * s, 0.194, -0.033),
            V(0.166 * s, 0.273, -0.068),
            u,
        )
    };
    let span = |a: f32, u: f32| {
        let radius = 1. - u * 0.99;
        ear(u) + V(0.076 * a.cos(), 0., 0.042 * a.sin() - s * 0.022 * a.cos()) * radius
    };
    m.rings(12, 5, |j, a| span(a, j as f32 * 0.17), COPPER, true);
    m.rings(
        12,
        4,
        |j, a| {
            let t = 0.672 + j as f32 * 0.109;
            ear(t) + (span(a, t) - ear(t)) * 1.07
        },
        FOXGLOVE,
        true,
    );
    let patch = |u: f32, v: f32| {
        let t = 0.045 + v * 0.702;
        let b = u * 2. - 1.;
        let w = 0.72 * b * (1. - v * 0.85);
        span(w.acos(), t) + Z * 0.003
    };
    m.sheet([5, 5], patch, wool(0x692e32));
    m.sheet(
        [4, 4],
        |a, b| patch(0.2 + a * 0.6, 0.05 + b * 0.65) + Z * 0.003,
        wool(0xd26749),
    );
    for j in 0..3 {
        let x = (j as f32 - 1.) * s;
        let p = base + V(0.019 * x + s * 0.013, 0.020, 0.039 - s * x * 0.005);
        tuft(
            m,
            p - Y * 0.019,
            p,
            p + V(0.011 * x, 0.039 + 0.028 * (1. - x.abs()), -0.014),
            0.014,
            SNOW,
        );
    }
    m.bend(0, |p| ((p.1 - base.1) / 0.19).max(0.).powi(2));
}

fn body(m: &mut Form) {
    m.ball(V(0., 0.304, -0.025), V(0.140, 0.135, 0.273), 20, RUST);
    m.ball(V(0., 0.312, 0.12), V(0.138, 0.153, 0.142), 16, COPPER);
    m.oval(
        V(0., 0.378, 0.196),
        [X * 0.127, Y * 0.143 + Z * 0.056, Z * 0.114],
        16,
        COPPER,
    );
    m.ball(V(0., 0.286, 0.21), V(0.118, 0.132, 0.089), 14, SNOW);
    for i in -2i32..=2 {
        let x = i as f32 * 0.041;
        tuft(
            m,
            V(x, 0.329, 0.226),
            V(x * 1.1, 0.274, 0.257 - 0.014 * i.abs() as f32),
            V(x * 1.44, 0.187 + 0.022 * i.abs() as f32, 0.232),
            0.039,
            if i % 2 == 0 { SNOW } else { SHADOW },
        );
    }
    for s in [-1., 1.] {
        m.oval(
            V(s * 0.086, 0.281, 0.15),
            [X * 0.051, Y * 0.083, Z * 0.072],
            12,
            COPPER,
        );
        m.oval(
            V(s * 0.086, 0.289, -0.172),
            [X * 0.062, Y * 0.09, Z * 0.081],
            12,
            RUST,
        );
    }
    let collar = V(0., 0.343, 0.212);
    m.ring(collar, X * 0.136, Z * 0.119 - Y * 0.037, 0.024, 20, SPRUCE);
    m.ring(
        collar - Y * 0.012,
        X * 0.146,
        Z * 0.128 - Y * 0.04,
        0.005,
        20,
        OAT,
    );
    let jingle = collar + V(0., -0.083, 0.122);
    m.ring(jingle + Y * 0.026, X * 0.014, Y * 0.021, 0.004, 10, BRASS);
    m.ball(jingle, V(0.03, 0.029, 0.028), 12, BRASS);
    piping(m, jingle, 0.03, 0.028, 0.003, EDGE);
    bead(m, jingle + V(0., -0.008, 0.027), 0.006, BOOT);
    let bag = V(-0.123, 0.315, -0.066);
    m.oval(bag, [X * 0.066, Y * 0.098, Z * 0.119], 14, HIDE);
    m.oval(
        bag + V(-0.04, 0.032, 0.),
        [X * 0.035, Y * 0.058, Z * 0.105],
        12,
        TOFFEE,
    );
    m.ring(bag - X * 0.076, Z * 0.026, Y * 0.022, 0.006, 12, BRASS);
    m.line(bag - X * 0.077, bag - X * 0.077 + Y * 0.025, 0.004, EDGE);
    for z in [-0.122, 0.006] {
        let path = |t: f32| V(0.15 * t.cos(), 0.31 + 0.136 * t.sin(), z);
        thread(m, 12, |t| path(t * PI), 0.015, HIDE);
        thread(m, 12, |t| path(t * PI) + Y * 0.014, 0.003, TOFFEE);
    }
    let roll = V(0.031, 0.458, -0.074);
    m.spine(
        &[
            (roll - Z * 0.115, 0.04),
            (roll - Z * 0.107, 0.049),
            (roll + Z * 0.092, 0.049),
            (roll + Z * 0.102, 0.041),
        ],
        12,
        SPRUCE,
    );
    for z in [-0.064, 0.047] {
        m.ring(roll + Z * z, X * 0.05, Y * 0.05, 0.009, 14, HIDE);
    }
    m.ring(roll - Z * 0.115, X * 0.034, Y * 0.034, 0.004, 12, CREAM);
}

fn tail(m: &mut Form) {
    let axis = |t: f32| {
        V(
            0.,
            0.317 - 0.153 * (t * PI).sin() + 0.275 * t,
            -0.219 - 0.57 * t + 0.121 * t * t,
        )
    };
    let brush = |m: &mut Form, a: f32, b: f32, c: Paint| {
        let samples: Vec<_> = (0..=10)
            .map(|i| {
                let t = a + (b - a) * i as f32 / 10.;
                (
                    axis(t),
                    (0.053 * (1. - t) + 0.112 * (PI * t).sin().max(0.).powf(0.64)).max(0.001),
                )
            })
            .collect();
        m.spine(&samples, 16, c);
    };
    brush(m, 0., 0.638, COPPER);
    brush(m, 0.63, 1., SNOW);
    for j in 0..9 {
        let angle = TAU * j as f32 / 9.;
        let dir = V(angle.cos(), angle.sin() * 0.67, angle.sin() * 0.74);
        tuft(
            m,
            axis(0.41) + dir * 0.093,
            axis(0.542) + dir * 0.115,
            axis(0.72 + (j % 2) as f32 * 0.034) + dir * 0.128,
            0.032,
            if j % 2 == 0 { COPPER } else { GINGER },
        );
    }
    for i in [-1., 1.] {
        tuft(
            m,
            axis(0.76) + X * (0.046 * i),
            axis(0.84) + X * (0.056 * i),
            axis(0.95) + V(0.054 * i, -0.002, -0.018),
            0.029,
            SNOW,
        );
    }
    m.bend(0, |p| ((-p.2 - 0.219) / 0.445).max(0.).powf(1.4));
}
