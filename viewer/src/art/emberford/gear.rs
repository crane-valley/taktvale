use super::*;

const HIDE: Paint = Paint(0x914831, 22, 0);
const RUSSET: Paint = Paint(0xbc673c, 22, 0);
const STEEL: Paint = Paint(0x4b6270, 19, 0);

pub(super) fn pack(m: &mut Form) {
    let origin = V::default();
    let panel = |a: f32| {
        let f = |v: f32| v.signum() * v.abs().powf(0.55);
        V(f(a.cos()) * 0.203, 0., f(a.sin()) * 0.113)
    };
    m.rings(
        20,
        6,
        |i, a| {
            let (h, s) = [
                (-0.17, 0.68),
                (-0.146, 0.93),
                (-0.096, 1.),
                (0.068, 1.),
                (0.093, 0.964),
                (0.117, 0.81),
            ][i];
            Y * h + panel(a) * s
        },
        HIDE,
        true,
    );
    m.rings(
        20,
        4,
        |i, a| {
            let (h, s) = [(0.022, 1.06), (0.056, 1.11), (0.115, 1.), (0.126, 0.89)][i];
            Y * (h - 0.048 * a.sin().max(0.).powi(2)) + panel(a) * s
        },
        RUSSET,
        true,
    );
    for s in [-1., 1.] {
        let p = V(s * 0.145, 0., 0.107);
        let strap = |v: f32| p + Y * (0.112 - v * 0.246) + Z * (0.021 * (PI * v).sin());
        m.sheet([2, 6], |u, v| strap(v) + X * (0.037 * (u - 0.5)), DARK);
        m.ring(strap(0.43), X * 0.027, Y * 0.027, 0.007, 8, BRASS);
        m.ball(strap(0.76), V(0.008, 0.008, 0.008), 6, EDGE);
    }
    let p = origin + Z * 0.135 - Y * 0.031;
    m.line(p, p + Z * 0.025, 0.086, INK);
    m.ring(p + Z * 0.023, X * 0.084, Y * 0.084, 0.012, 20, BRASS);
    for side in [1., -1.] {
        m.jewel(
            p + Z * 0.034 + Y * 0.031 * side,
            X * 0.025,
            Y * 0.054,
            Z * 0.008,
            if side > 0. { EDGE } else { JADE },
        );
    }
    m.ball(p + Z * 0.047, V(0.014, 0.014, 0.014), 8, GEM);

    // Sling the sheathed sabre diagonally beneath the roll so both hands are free.
    let h = V(-0.294, 0.016, -0.076);
    let dir = V(0.79, -0.61, 0.).unit();
    let edge = Z.cross(dir);
    let at = |u: f32| h + dir * u + Y * 0.07 * u * u;
    let line = |i: usize| [0., 0.41, 0.69, 0.81, 0.837][i];
    m.rings(
        10,
        5,
        |i, t| {
            at(line(i)) + (edge * (0.054 * t.cos()) + Z * (0.031 * t.sin())) * (1. - line(i) * 0.38)
        },
        INK,
        true,
    );
    m.line(at(-0.236), h, 0.027, CORD);
    for i in 0..8 {
        let p = at(-0.026 * i as f32);
        m.ring(
            p,
            edge * 0.03,
            Z * 0.029,
            0.004,
            9,
            if i % 2 == 0 { BRASS } else { LINEN },
        );
    }
    m.line(h - edge * 0.084, h + edge * 0.084, 0.025, BRASS);
    for t in [-0.246, 0.041, 0.729, 0.797] {
        m.line(
            at(t),
            at(t + 0.032),
            if t > 0.5 { 0.042 } else { 0.051 },
            BRASS,
        );
    }
    m.ball(at(-0.246), V(0.038, 0.038, 0.038), 9, GLAZE);
}

pub(super) fn lamp(m: &mut Form) {
    let p = -Y * 0.165;
    m.ring(-Y * 0.042, X * 0.032, Y * 0.043, 0.008, 10, BRASS);
    m.lathe(
        p,
        &[
            (-0.081, 0.042, 0.042),
            (-0.048, 0.071, 0.071),
            (0., 0.082, 0.082),
            (0.046, 0.073, 0.073),
            (0.081, 0.042, 0.042),
        ],
        12,
        Paint(0xffac39, 3, 0),
    );
    for s in [-1., 1.] {
        let c = p + Y * (0.073 * s);
        m.line(c - Y * 0.009, c + Y * 0.01, 0.063, DARK);
        m.ring(c, X * 0.064, Z * 0.064, 0.006, 14, BRASS);
    }
    for i in 0..6 {
        let a = i as f32 * TAU / 6.;
        let dir = V(a.cos(), 0., a.sin());
        m.stroke(
            &samples(6, |v| {
                p + Y * ((v - 0.5) * 0.145) + dir * (0.054 + 0.029 * (PI * v).sin())
            }),
            0.005,
            5,
            BRASS,
        );
    }
    m.jewel(p - Y * 0.103, X * 0.023, Y * 0.046, Z * 0.023, GLAZE);
}

pub(super) fn hammer(m: &mut Form) {
    let p = Y * 0.421;
    m.line(-Y * 0.102, Y * 0.398, 0.034, HIDE);
    m.line(-Y * 0.103, -Y * 0.067, 0.043, BRASS);
    m.line(Y * 0.134, Y * 0.314, 0.043, DARK);
    for i in 0..4 {
        m.ring(
            Y * (0.142 + i as f32 * 0.051),
            X * 0.045,
            Z * 0.045,
            0.006,
            10,
            BRASS,
        );
    }
    m.spine(
        &[
            (p - Z * 0.204, 0.092),
            (p - Z * 0.167, 0.109),
            (p, 0.102),
            (p + Z * 0.156, 0.102),
            (p + Z * 0.189, 0.09),
        ],
        8,
        STEEL,
    );
    for s in [-1., 1.] {
        let q = p + Z * (0.113 * s);
        m.line(q - Z * 0.021, q + Z * 0.021, 0.11, BRASS);
        m.jewel(p + X * (0.1 * s), Y * 0.081, Z * 0.063, X * 0.019 * s, EDGE);
        m.jewel(
            p + X * (0.115 * s),
            Y * 0.049,
            Z * 0.033,
            X * 0.011 * s,
            GEM,
        );
    }
}
