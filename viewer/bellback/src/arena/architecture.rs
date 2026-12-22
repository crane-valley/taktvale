use super::LAKE;
use taktvale_bellback::{
    math::{V, X, Y, Z},
    mesh::{CLOTH, GLOW, GOLD, Mesh, STONE, WOOD},
};

const RED: u32 = 0x791c12;
const CUT_RED: u32 = 0xa6341b;
const CHARCOAL: u32 = 0x202e31;
const GILT: u32 = 0x916038;

pub(super) fn build(m: &mut Mesh) {
    bridge(m, V(0., -0.025, -19.25), X, -Z, 8.48, 4.55);
    m.block(V(0., -0.99, -26.0), V(10.8, 1.93, 6.10), 0x373b3c, STONE);
    gate(m, V(0., -0.025, -25.4));
    gate_terrace(m);
    bridge(m, V(-19.10, -0.12, 4.20), Z, -X, 8.05, 2.45);

    hall(m, V(-15.7, 0.13, -39.0));
    tower(m, V(13.9, 0.16, -38.5));
    balustrades(m);
    for (at, height) in [
        (V(-7.8, -0.12, -26.8), 2.4),
        (V(6.1, -0.11, -28.3), 2.65),
        (V(-3.04, -0.18, -17.6), 1.98),
        (V(3.04, -0.18, -17.6), 1.98),
        (V(-12.9, -0.21, -16.45), 2.5),
        (V(12.7, -0.21, -16.42), 2.35),
        (V(16.3, -0.35, -8.9), 2.1),
        (V(-16.0, -0.23, 10.6), 1.75),
        (V(-27., -0.38, 4.5), 2.34),
        (V(23.1, -0.45, 6.3), 1.75),
    ] {
        lantern(m, at, height);
    }
}

fn bridge(m: &mut Mesh, p: V, right: V, along: V, length: f32, width: f32) {
    let rows = (length / 0.29).ceil() as usize;
    for i in 0..rows {
        let u = (i as f32 + 0.5) / rows as f32;
        let at = p + along * ((u - 0.5) * length) + Y * (0.32 * 4. * u * (1. - u));
        let colour = if i % 4 == 0 { 0x453c31 } else { 0x514131 };
        m.box_axes(
            at - Y * 0.095,
            right * width,
            Y * 0.19,
            along * (length / rows as f32 - 0.022),
            colour,
            WOOD,
        );
    }
    let path = |t: f32, side: f32| {
        let lift = 0.32 * 4. * t * (1. - t);
        p + along * ((t - 0.5) * (length - 0.22)) + right * (side * (width * 0.5 - 0.1)) + Y * lift
    };
    for side in [-1., 1.] {
        for i in 0..7 {
            let at = path(i as f32 / 6., side);
            if matches!(i, 1 | 5) {
                m.taper(
                    V(at.0, LAKE - 0.15, at.2),
                    at,
                    [0.185, 0.15],
                    6,
                    0x3a3833,
                    WOOD,
                );
            }
            m.block(at + Y * 0.29, V(0.12, 0.59, 0.12), RED, WOOD);
            m.block(at + Y * 0.59, V(0.155, 0.052, 0.155), GILT, GOLD);
            if i < 6 {
                let following = path((i + 1) as f32 / 6., side);
                m.rod(at + Y * 0.50, following + Y * 0.50, 0.052, RED, WOOD);
            }
        }
    }
}

fn lantern(m: &mut Mesh, p: V, height: f32) {
    let footing = V(p.0, LAKE - 0.14, p.2);
    m.taper(footing, p, [0.43, 0.32], 7, 0x373934, STONE);
    m.taper(p, p + Y * 0.11, [0.38, 0.30], 7, 0x454742, STONE);
    m.taper(
        p + Y * 0.11,
        p + Y * (height - 0.33),
        [0.079, 0.071],
        6,
        RED,
        WOOD,
    );
    let head = p + Y * (height - 0.34);
    m.taper(
        head - Y * 0.18,
        head - Y * 0.094,
        [0.135, 0.14],
        8,
        GILT,
        GOLD,
    );
    let s = 0.46;
    m.block(head - Y * 0.04, V(s * 1.13, 0.10, s * 1.13), CHARCOAL, WOOD);
    m.block(head + Y * 0.17, V(s, 0.35, s), 0xed7931, GLOW);
    for x in [-1., 1.] {
        for z in [-1., 1.] {
            m.block(
                head + V(x * s * 0.51, 0.17, z * s * 0.51),
                V(0.034, 0.39, 0.034),
                0x482c24,
                WOOD,
            );
        }
    }
    m.taper(
        head + Y * 0.36,
        head + Y * 0.58,
        [s * 0.81, s * 0.19],
        8,
        CHARCOAL,
        STONE,
    );
}

// A low bell-shaped hip and rising eave tips carried by closely spaced tile bands.
fn roof(m: &mut Mesh, base: V, width: f32, depth: f32, rise: f32) {
    const ROWS: usize = 10;
    const BAYS: usize = 17;
    const TILES: [u32; 5] = [0x243b3d, 0x293f3d, 0x2d4543, 0x294143, 0x304544];
    let profile = |u: f32, v: f32| {
        let lip = v.abs();
        let flare = lip.powi(3) * (0.13 + 0.52 * u.abs().powi(5));
        base + V(
            u * width * (0.33 + 0.17 * lip),
            flare + rise * (1. - lip).powf(1.55),
            v * depth * 0.5,
        )
    };
    let du = 2. / BAYS as f32;
    for row in 0..ROWS {
        let a = -1. + 2. * row as f32 / ROWS as f32;
        let b = -1. + 2. * (row + 1) as f32 / ROWS as f32;
        for col in 0..BAYS {
            let u = -1. + du * col as f32;
            let v = u + du;
            let rib = du * 0.09;
            m.quad(
                [profile(u, a), profile(u, b), profile(v, b), profile(v, a)],
                Y,
                TILES[(col * 7 + row * 3) % TILES.len()],
                STONE,
            );
            m.quad(
                [
                    profile(u, a),
                    profile(u, b),
                    profile(u + rib, b),
                    profile(u + rib, a),
                ]
                .map(|p| p + Y * 0.020),
                Y,
                0x192e31,
                STONE,
            );
        }
        for u in [-1., 1.] {
            m.rod(profile(u, a), profile(u, b), 0.088, 0x28282c, WOOD);
        }
    }
    for v in [-1., 1.] {
        for col in 0..BAYS {
            let a = profile(-1. + du * col as f32, v);
            let b = profile(-1. + du * (col + 1) as f32, v);
            m.rod(a, b, 0.096, 0x1b292e, WOOD);
            m.rod(a - Y * 0.145, b - Y * 0.145, 0.045, 0x735036, GOLD);
        }
    }
    let ends = [profile(-1., 0.), profile(1., 0.)];
    m.rod(
        ends[0] + Y * 0.027,
        ends[1] + Y * 0.027,
        0.114,
        0x142c32,
        STONE,
    );
    for (i, p) in ends.into_iter().enumerate() {
        let right = X * if i == 0 { -1. } else { 1. };
        m.taper(
            p,
            p + right * 0.30 + Y * 0.58,
            [0.135, 0.037],
            6,
            GILT,
            GOLD,
        );
    }
}

pub(super) fn arrival(m: &mut Mesh) {
    gate(m, V(0., -0.02, -15.45));
    for side in [-1., 1.] {
        lantern(m, V(6.1 * side, 0., -14.33), 2.15);
        lantern(m, V(6.1 * side, 0., 14.33), 2.15);
    }
}

fn gate(m: &mut Mesh, base: V) {
    for side in [-1., 1.] {
        let p = base + X * (3.56 * side);
        m.taper(
            p - Y * 0.055,
            p + Y * 0.49,
            [0.65, 0.47],
            8,
            0x42423d,
            STONE,
        );
        m.taper(
            p + Y * 0.43,
            p + V(-side * 0.12, 5.76, 0.),
            [0.43, 0.33],
            10,
            RED,
            WOOD,
        );
        for y in [0.58, 0.89, 4.79, 5.53] {
            m.taper(
                p + Y * y,
                p + Y * (y + 0.085),
                [0.445, 0.445],
                8,
                GILT,
                GOLD,
            );
        }
        for z in [-0.84, 0.84] {
            let a = p + V(0., 4.48, z);
            let b = p + V(side * 0.96, 5.48, z);
            m.rod(a, b, 0.16, RED, WOOD);
        }
        for i in 0..4 {
            let lift = 5.02 + i as f32 * 0.18;
            m.block(
                p + Y * lift,
                V(0.89 + i as f32 * 0.32, 0.155, 0.81 + i as f32 * 0.32),
                CUT_RED,
                WOOD,
            );
        }
    }
    rope(m, base + Z * 0.51);
    m.block(base + Y * 4.46, V(8.91, 0.24, 0.57), RED, WOOD);
    m.block(base + Y * 5.16, V(10.06, 0.31, 0.63), CUT_RED, WOOD);
    m.block(
        base + V(0., 4.77, 0.387),
        V(0.94, 0.94, 0.14),
        0x302b29,
        WOOD,
    );
    m.halo(base + V(0., 4.78, 0.48), X, Y, 0.24, GILT, GOLD);
    roof(m, base + Y * 5.69, 11.28, 3.17, 1.24);
}

fn hall(m: &mut Mesh, base: V) {
    m.block(base - Y * 0.24, V(14.0, 0.56, 7.92), 0x383932, STONE);
    m.block(
        base + V(0., 1.64, -0.58),
        V(9.75, 3.18, 4.83),
        0x3d362c,
        WOOD,
    );
    for i in -3..=3 {
        for z in [-3.1, 2.9] {
            let p = base + V(i as f32 * 1.72, 0.15, z);
            m.taper(p, p + Y * 3.52, [0.14, 0.12], 7, RED, WOOD);
            m.block(p + Y * 3.22, V(0.49, 0.19, 0.47), CUT_RED, WOOD);
        }
        for j in [-1., 1.] {
            m.block(
                base + V(i as f32 * 1.42 + j * 0.20, 1.78, 1.864),
                V(0.07, 2.05, 0.08),
                0x79664b,
                WOOD,
            );
        }
    }
    m.block(base + Y * 3.65, V(13.75, 0.34, 6.42), CUT_RED, WOOD);
    roof(m, base + Y * 3.98, 16.8, 9.22, 2.46);
    m.block(base + Y * 5.85, V(5.56, 0.59, 2.2), RED, WOOD);
    roof(m, base + Y * 6.18, 7.62, 3.23, 0.94);
    for i in 0..3 {
        let f = i as f32;
        m.block(
            base + V(0., -0.09 - 0.11 * f, 4.16 + 0.39 * f),
            V(4.65, 0.21, 0.44),
            0x514f43,
            STONE,
        );
    }
}

fn tower(m: &mut Mesh, base: V) {
    m.block(base - Y * 0.35, V(6.2, 0.76, 5.5), 0x44453e, STONE);
    for (y, span) in [(0., 6.1), (2.82, 4.69), (5.29, 3.44)] {
        let p = base + Y * y;
        m.block(p + Y * 1.10, V(span * 0.69, 2.18, span * 0.60), RED, WOOD);
        for side in [-1., 1.] {
            let line = p + V(side * span * 0.17, 1.15, span * 0.304);
            m.block(line, V(span * 0.23, 1.19, 0.065), 0x293536, WOOD);
            m.block(line + Z * 0.046, V(0.057, 1.32, 0.057), GILT, GOLD);
        }
        m.block(
            p + Y * 1.94,
            V(span * 0.85, 0.17, span * 0.76),
            CUT_RED,
            WOOD,
        );
        roof(m, p + Y * 2.08, span, span * 0.87, span * 0.20);
    }
    m.taper(
        base + Y * 7.88,
        base + Y * 9.88,
        [0.092, 0.034],
        7,
        GILT,
        GOLD,
    );
    for i in 0..6 {
        let f = i as f32;
        let p = base + Y * (8.13 + f * 0.22);
        let width = 0.29 - f * 0.034;
        m.taper(p, p + Y * 0.07, [width, width * 0.86], 8, GILT, GOLD);
    }
}

fn rope(m: &mut Mesh, base: V) {
    let line = |t: f32| base + V(t * 3.46, 3.79 + t * t * 0.46, 0.);
    let braid = |t: f32, strand: f32| {
        let a = t * 46. + strand * std::f32::consts::TAU / 3.;
        line(t) + V(0., 0.045 * a.sin(), 0.045 * a.cos())
    };
    for i in 0..32 {
        let t = -1. + 2. * i as f32 / 32.;
        let n = t + 2. / 32.;
        for strand in 0..3 {
            let shade = [0xaf7540, 0x8e5d34, 0x9a6b38][strand];
            m.taper(
                braid(t, strand as f32),
                braid(n, strand as f32),
                [0.039, 0.039],
                4,
                shade,
                WOOD,
            );
        }
    }
    for (i, t) in [-0.74, -0.35, 0.04, 0.42, 0.76].into_iter().enumerate() {
        let p = line(t) - Y * 0.02;
        let lean = if i % 2 == 0 { 0.09 } else { -0.06 };
        m.taper(
            p,
            p + V(lean * 0.40, -0.37, 0.025),
            [0.052, 0.029],
            6,
            0xab7540,
            WOOD,
        );
        let q = p + V(lean, -0.37, 0.025);
        m.tri(
            [q + X * 0.065, q - X * 0.061, q + V(lean, -0.20, 0.025)],
            Z,
            0xd7b283,
            CLOTH,
        );
        m.tri(
            [
                q + V(-0.025, -0.13, 0.020),
                q + V(0.09, -0.15, 0.036),
                q + V(lean * 1.8, -0.31, 0.055),
            ],
            Z,
            0xb99166,
            CLOTH,
        );
    }
}

fn gate_terrace(m: &mut Mesh) {
    // Shallow masonry steps and two dyed screens define the threshold beside the open bridge.
    for i in -5_i32..=5 {
        let x = i as f32 * 0.93;
        if i.abs() > 2 {
            m.block(V(x, -0.28, -22.96), V(0.898, 0.43, 0.32), 0x4e5149, STONE);
            m.block(V(x, -0.61, -22.90), V(0.878, 0.20, 0.35), 0x3e453e, STONE);
        }
        m.block(V(x, -0.014, -23.43), V(0.89, 0.052, 0.54), 0x535347, STONE);
    }
    for side in [-1., 1.] {
        let p = V(side * 4.63, -0.025, -27.47);
        for dx in [-0.66, 0.66] {
            let q = p + X * dx;
            m.block(q - Y * 0.24, V(0.34, 0.50, 0.33), 0x41443e, STONE);
            m.taper(q, q + Y * 2.95, [0.062, 0.052], 6, RED, WOOD);
            m.taper(q + Y * 2.95, q + Y * 3.13, [0.095, 0.025], 6, GILT, GOLD);
        }
        m.rod(
            p + V(-0.78, 2.79, 0.),
            p + V(0.78, 2.79, 0.),
            0.075,
            0x533327,
            WOOD,
        );
        let curtain = |u: f32, v: f32| {
            p + V(
                u * 0.59 + 0.061 * v * v * side,
                2.75 - v * 2.39,
                0.052 * (u * 18.).sin() + v * v * 0.075,
            )
        };
        for col in 0..14 {
            let u = -1. + 2. * col as f32 / 14.;
            let v = u + 2. / 14.;
            m.quad(
                [
                    curtain(u, 0.),
                    curtain(v, 0.),
                    curtain(v, 1.),
                    curtain(u, 1.),
                ],
                Z,
                if col % 3 == 0 { 0x813126 } else { 0x651e1a },
                CLOTH,
            );
            for hem in [0.10, 0.83, 0.93] {
                m.quad(
                    [
                        curtain(u, hem),
                        curtain(v, hem),
                        curtain(v, hem + 0.025),
                        curtain(u, hem + 0.025),
                    ]
                    .map(|p| p + Z * 0.003),
                    Z,
                    0xb78248,
                    GOLD,
                );
            }
        }
    }
}

fn balustrades(m: &mut Mesh) {
    // The low stone at the camera-side corners remains open between the approaches.
    for (starts, ends, bays) in [
        (V(-13.7, 0., -15.48), V(-3.15, 0., -15.48), 6),
        (V(3.15, 0., -15.48), V(13.7, 0., -15.48), 6),
        (V(-15.47, 0., -13.45), V(-15.47, 0., -5.15), 5),
        (V(15.47, 0., -12.8), V(15.47, 0., -3.05), 6),
    ] {
        let d = (ends - starts).unit();
        let n = d.cross(Y);
        for i in 0..=bays {
            let p = starts.blend(ends, i as f32 / bays as f32);
            m.block(p - Y * 0.20, V(0.48, 0.46, 0.48), 0x434740, STONE);
            m.taper(p, p + Y * 0.82, [0.126, 0.109], 7, RED, WOOD);
            m.taper(p + Y * 0.82, p + Y * 0.91, [0.16, 0.14], 8, GILT, GOLD);
            if i == bays {
                continue;
            }
            let q = starts.blend(ends, (i + 1) as f32 / bays as f32);
            let length = (q - p).length();
            let centre = p.blend(q, 0.5);
            for y in [0.33, 0.71] {
                m.box_axes(
                    centre + Y * y,
                    d * length,
                    Y * 0.11,
                    n * 0.15,
                    CUT_RED,
                    WOOD,
                );
            }
            for f in [0.34, 0.66] {
                let a = p.blend(q, f);
                m.rod(a + Y * 0.34, a + Y * 0.73, 0.035, 0x503a2a, WOOD);
            }
        }
    }

    for side in [-1., 1.] {
        let p = V(side * 13.87, -0.42, 15.64);
        // Outline a low carved stone at the corners without crossing the floor edge.
        m.taper(p, p + Y * 0.61, [0.51, 0.36], 8, 0x40463c, STONE);
        m.taper(p + Y * 0.60, p + Y * 0.68, [0.39, 0.38], 8, 0x6f6b50, STONE);
        m.halo(p + V(0., 0.36, 0.364), X, Y, 0.115, 0x8c7142, GOLD);
    }
}
