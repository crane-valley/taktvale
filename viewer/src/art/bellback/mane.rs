use super::*;

const PATINA: Paint = Paint(0x308e8b, 19, 0);
const PEARL: Paint = Paint(0xffedbf, 21, 0);
const MINT: Paint = Paint(0x84d5bb, 19, 0);

// A swept, flattened lock. The ridge follows the same profile as the body so
// the inlay stays on the curved surface at grazing angles.
fn lock(m: &mut Form, knots: [V; 4], width: f32, normal: V, shade: Paint, trim: Paint) {
    let [a, b, c, d] = knots;
    let at = |t: f32| curve(a, b, c, t).blend(curve(b, c, d, t), t);
    let shape = |t: f32, angle: f32| {
        let axis = (at(t + 0.002) - at(t - 0.002)).unit();
        let side = axis.cross(normal).unit();
        let face = side.cross(axis);
        let r = width * (0.021 + 0.62 * (1. - t) + 0.78 * (PI * t).sin().max(0.) * (1. - 0.31 * t));
        at(t) + (side * angle.cos() + face * (0.65 * angle.sin())) * r
    };
    m.rings(10, 13, |j, w| shape(j as f32 / 12., w), shade, true);
    let cut = (0..=10)
        .map(|j| {
            let t = j as f32 / 10.;
            (
                shape(0.08 + 0.84 * t, 1.37 + t * 0.76),
                width * (0.025 + 0.11 * (PI * t).sin().max(0.)),
            )
        })
        .collect::<Vec<_>>();
    m.spine(&cut, 6, trim);
}

pub(super) fn mane(m: &mut Form) {
    let f = V(0.58, 0., -0.815);
    // The outer fan frames the antler sockets. Keep the jaw and its hinges clear.
    for (end, bend, w, finish, trim) in [
        (
            V(1.20, 1.16, 0.46),
            V(1.54, 0.37, 0.18),
            0.259,
            JADE_BLUE,
            BRASS,
        ),
        (
            V(1.77, 0.75, 0.63),
            V(1.72, 0.11, 0.16),
            0.265,
            VERDIGRIS,
            SEAFOAM,
        ),
        (
            V(1.85, 0.26, 0.77),
            V(1.64, -0.29, 0.48),
            0.297,
            JADE_BLUE,
            BRASS,
        ),
        (
            V(1.67, -0.22, 0.76),
            V(1.45, -0.82, 0.15),
            0.266,
            PLATE,
            SEAFOAM,
        ),
        (
            V(1.33, -0.66, 0.48),
            V(1.06, -0.96, -0.07),
            0.238,
            JADE_BLUE,
            BRASS,
        ),
        (
            V(0.81, -1.00, 0.12),
            V(0.84, -0.67, -0.18),
            0.19,
            PLATE,
            SEAFOAM,
        ),
    ] {
        let root = V(0.60, 0.06 + 0.32 * end.1, -0.136);
        lock(
            m,
            [root, root + V(0.38, -0.17, -0.172), bend, end],
            w,
            f,
            finish,
            trim,
        );
    }
    for (root, hump, point, w, shade, edge) in [
        (
            V(0.60, 0.44, -0.40),
            V(1.33, 0.42, -0.36),
            V(1.44, 0.99, 0.03),
            0.142,
            PEARL,
            EDGE,
        ),
        (
            V(0.70, 0.23, -0.53),
            V(1.49, 0.09, -0.43),
            V(1.72, 0.62, -0.044),
            0.175,
            MINT,
            PEARL,
        ),
        (
            V(0.71, 0.02, -0.49),
            V(1.59, -0.30, -0.30),
            V(1.72, 0.092, 0.02),
            0.173,
            PATINA,
            EDGE,
        ),
        (
            V(0.68, -0.16, -0.47),
            V(1.30, -0.65, -0.22),
            V(1.53, -0.36, 0.02),
            0.159,
            JADE_BLUE,
            MINT,
        ),
        (
            V(0.66, -0.21, -0.39),
            V(0.94, -0.87, -0.39),
            V(1.17, -0.74, -0.17),
            0.131,
            VERDIGRIS,
            EDGE,
        ),
    ] {
        lock(
            m,
            [root, root + V(0.27, -0.10, -0.08), hump, point],
            w,
            f,
            shade,
            edge,
        );
    }
}

pub(super) fn beard(m: &mut Form) {
    for i in -2_i32..=2 {
        let j = i as f32;
        let k = j.abs();
        let p = V(j * 0.136, -0.226, -0.527 + 0.048 * k);
        lock(
            m,
            [
                p,
                p + V(j * 0.055, -0.22, -0.139),
                V(j * 0.27, -0.596 + k * 0.06, -0.694),
                V(j * 0.328, -0.796 + k * 0.179, -0.187),
            ],
            0.139 - k * 0.012,
            -Z,
            if i % 2 == 0 { JADE_BLUE } else { PATINA },
            if i == 0 { EDGE } else { MINT },
        );
    }
    for s in [-1., 1.] {
        lock(
            m,
            [
                V(0.11 * s, -0.215, -0.565),
                V(0.192 * s, -0.344, -0.781),
                V(0.437 * s, -0.433, -0.59),
                V(0.593 * s, -0.271, -0.423),
            ],
            0.08,
            -Z,
            PEARL,
            BRASS,
        );
    }
}

pub(super) fn brows(m: &mut Form) {
    lock(
        m,
        [
            V(0.11, 0.261, -1.156),
            V(0.38, 0.428, -1.31),
            V(0.87, 0.45, -0.961),
            V(1.166, 0.788, -0.602),
        ],
        0.126,
        -Z,
        BRASS,
        EDGE,
    );
    lock(
        m,
        [
            V(0.234, 0.352, -1.072),
            V(0.555, 0.558, -1.159),
            V(0.815, 0.552, -0.786),
            V(0.862, 0.96, -0.586),
        ],
        0.103,
        -Z,
        PEARL,
        EDGE,
    );
    lock(
        m,
        [
            V(0.245, 0.523, -0.813),
            V(0.509, 0.649, -0.92),
            V(0.512, 0.949, -0.587),
            V(0.433, 1.151, -0.325),
        ],
        0.154,
        -Z,
        JADE_BLUE,
        BRASS,
    );
}

pub(super) fn whiskers(m: &mut Form) {
    let lash = |t: f32| {
        let a = V(0.406, -0.184, -1.096);
        let b = V(1.726, -0.84, -1.463);
        let c = V(2.093, 0.276, -0.59);
        let d = V(1.831, 0.479, -0.201);
        curve(a, b, c, t).blend(curve(b, c, d, t), t)
    };
    let strip = (0..=24)
        .map(|i| {
            let t = i as f32 / 24.;
            (lash(t), 0.004 + 0.054 * (1. - t).powf(0.69))
        })
        .collect::<Vec<_>>();
    m.spine(&strip, 9, PEARL);
    for (t, r, c) in [
        (0.04, 0.073, BRASS),
        (0.08, 0.061, RED),
        (0.12, 0.062, BRASS),
    ] {
        band(m, lash(t), lash(t + 0.028), r, c);
    }
    lock(
        m,
        [
            lash(0.58),
            V(1.882, -0.167, -0.863),
            V(1.988, 0.095, -0.572),
            V(1.982, 0.319, -0.216),
        ],
        0.045,
        -Z,
        BRASS,
        EDGE,
    );
}
