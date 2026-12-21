use super::*;
use crate::shrine;

const VERMILION: u32 = 0xdf4024;
const LACQUER: u32 = 0xa42223;
const EBONY: u32 = 0x162735;
const LEAF: u32 = 0xfab95c;
const ROOF: u32 = 0x135061;

pub(super) fn landing(m: &mut Mesh, lo: V, hi: V, id: u32, rng: &mut Noise) {
    let size = hi - lo;
    let p = (lo + hi) * 0.5;
    let top = p + Y * size.1 * 0.5;
    m.block(p - Y * 0.13, size - Y * 0.26, 0x596766, 14.);
    let stone = id == 3 || id == 5;
    let surface = if stone { STONE } else { TURF };
    let base = if stone { 0xabac92 } else { 0x82a34f };
    m.block(top - Y * 0.13, V(size.0, 0.26, size.2), base, surface);
    for v in [X, Z] {
        let right = Y.cross(v);
        for sign in [-1., 1.] {
            let front = v * sign;
            let w = size.dot(right).abs();
            let edge = top + front * size.dot(v) * 0.5;
            let n = (w * 0.87).ceil() as usize;
            for j in 0..n {
                let q = edge + right * (((j as f32 + 0.5) / n as f32 - 0.5) * w);
                m.box_axes(
                    q - Y * 0.43,
                    right * (w / n as f32 - 0.013),
                    Y * 0.479,
                    front * 0.119,
                    rng.choice(&[0x656b71, 0x838479, 0x746b63, 0x777874]),
                    STONE,
                );
                m.box_axes(
                    q - Y * 0.118,
                    right * (w / n as f32 - 0.016),
                    Y * 0.221,
                    front * 0.206,
                    0xa1987a,
                    STONE,
                );
                if !stone && q.0.abs() > 2.6 && rng.next() < 0.64 {
                    m.stone(
                        q + front * 0.079 - Y * 0.291,
                        V(0.33, rng.between(0.16, 0.37), 0.48),
                        7,
                        0x678d39,
                        TURF,
                    );
                }
            }
        }
    }
    if stone {
        m.block(
            top - Y * 0.047,
            V(size.0 + 0.15, 0.097, size.2 + 0.15),
            0xb2a58a,
            STONE,
        );
        for radius in [0.59, 0.88] {
            m.halo(top + Y * 0.009, X, Z, radius, 0xe6a14b, GOLD);
        }
    }
    if id == 5 {
        isle(m, top);
    }
    if matches!(id, 1 | 2 | 4) {
        let x = if id == 4 { 12. } else { 0. };
        for i in 0..(size.2 / 0.62).floor() as u32 {
            let z = if id == 1 {
                lo.2 + 0.307 + i as f32 * 0.62
            } else {
                hi.2 - 0.307 - i as f32 * 0.62
            };
            for k in -1..=1 {
                let q = V(x + k as f32 * 0.929, hi.1, z);
                let colour = rng.choice(&[0xb9a384, 0xd5be98, 0xcab38c]);
                m.block(q - Y * 0.041, V(0.91, 0.097, 0.596), colour, PATH);
            }
        }
    }
}
pub(super) fn lamp(m: &mut Mesh, foot: V, h: f32, lit: bool) {
    let p = |t| foot + Y * (t * h);
    for (a, b, r, s, colour, kind) in [
        (0., 0.13, 0.26, 0.22, 0x686c64, STONE),
        (0.13, 0.47, 0.13, 0.077, 0x918673, STONE),
        (0.44, 0.52, 0.14, 0.24, 0x697676, STONE),
        (0.52, 0.55, 0.225, 0.20, LEAF, GOLD),
        (0.55, 0.82, 0.15, 0.15, 0xffba59, 18.),
        (0.82, 0.87, 0.32, 0.30, EBONY, STONE),
        (0.87, 1.02, 0.32, 0.081, ROOF, STONE),
        (1.01, 1.11, 0.07, 0.036, LEAF, GOLD),
    ] {
        m.taper(p(a), p(b), [r * h, s * h], 8, colour, kind);
    }
    for j in 0..4 {
        let d = Z.offset(TAU * j as f32 / 4. + 0.78) * h * 0.159;
        m.rod(p(0.54) + d, p(0.84) + d, 0.019 * h, 0x483427, WOOD);
    }
    if lit {
        m.light(p(0.675), h * 2.92, 0xff9147, 2.73);
    }
}

fn finial(m: &mut Mesh, p: V, scale: f32) {
    let s = V(0.141, 0.132, 0.141) * scale;
    m.stone(p, s, 10, 0x175063, 19.);
    m.taper(
        p + Y * (0.11 * scale),
        p + Y * (0.27 * scale),
        [0.081 * scale, 0.006],
        9,
        LEAF,
        GOLD,
    );
    m.rod(
        p - Y * (0.086 * scale),
        p - Y * (0.144 * scale),
        0.138 * scale,
        LEAF,
        GOLD,
    );
}

pub(super) fn deck(m: &mut Mesh, a: V, b: V, i: u32, rng: &mut Noise) {
    let y = b.1;
    let z = (a.2 + b.2) * 0.5;
    let centre = V(0., y, z);
    m.block(centre - Y * 0.164, V(3.32, 0.17, 0.745), 0x812a1c, WOOD);
    for n in -1..=1 {
        let p = centre + Z * (n as f32 * 0.25);
        m.block(
            p - Y * 0.041,
            V(3.45, 0.082, 0.241),
            rng.choice(&[0xbc5d34, 0x9b4029, 0xb35132, 0xd57240]),
            WOOD,
        );
        for sign in [-1., 1.] {
            m.stone(
                p + X * 1.24 * sign,
                V(0.025, 0.006, 0.025),
                5,
                0xa57445,
                GOLD,
            );
        }
    }
    for sign in [-1., 1.] {
        let rail = centre + X * 1.59 * sign;
        let high = rail + Y * 1.04;
        m.block(rail + Y * 0.088, V(0.192, 0.176, 0.746), LACQUER, WOOD);
        m.block(
            rail + Y * 0.103 + X * sign * 0.095,
            V(0.015, 0.024, 0.746),
            LEAF,
            GOLD,
        );
        m.block(rail + Y * 0.46, V(0.097, 0.86, 0.103), VERMILION, WOOD);
        m.block(rail + Y * 0.145, V(0.132, 0.24, 0.129), EBONY, 19.);
        if i.is_multiple_of(2) {
            m.block(high - Y * 0.024, V(0.226, 0.25, 0.22), VERMILION, WOOD);
            finial(m, high + Y * 0.21, 0.96);
        }
    }
}
pub(super) fn bridge(m: &mut Mesh) {
    let curve = |z: f32| 0.49 + 1.48 * ((6. + z) * std::f32::consts::PI / 12.).sin();
    for sign in [-1., 1.] {
        for i in 0..32 {
            let z = i as f32 * 0.375 - 6.;
            let at = |s: f32| V(1.59 * sign, curve(s), s);
            let a = at(z);
            let b = at(z + 0.375);
            for (h, r, c, mat) in [
                (1.021, 0.093, VERMILION, WOOD),
                (1.1, 0.023, LEAF, GOLD),
                (0.745, 0.046, LACQUER, WOOD),
                (0.31, 0.049, VERMILION, WOOD),
                (-0.22, 0.246, LACQUER, WOOD),
                (-0.416, 0.082, EBONY, 19.),
            ] {
                m.taper(a + Y * h, b + Y * h, [r, r], 10, c, mat);
            }
            m.rod(
                a - Y * 0.265 + X * sign * 0.23,
                b - Y * 0.265 + X * sign * 0.23,
                0.031,
                LEAF,
                GOLD,
            );
            let pair = if i % 2 == 0 {
                (0.31, 0.745)
            } else {
                (0.745, 0.31)
            };
            m.rod(a + Y * pair.0, b + Y * pair.1, 0.031, VERMILION, WOOD);
        }
        for z in [-5.79, -3.91, 3.91, 5.79] {
            let p = V(1.398 * sign, curve(z), z);
            m.taper(
                V(p.0, -0.41, z),
                p - Y * 0.22,
                [0.245, 0.205],
                10,
                0xad2e27,
                WOOD,
            );
            m.taper(
                V(p.0, -0.44, z),
                V(p.0, 0.32, z),
                [0.351, 0.28],
                10,
                0x454543,
                STONE,
            );
            m.taper(
                V(p.0, 0.27, z),
                V(p.0, 0.35, z),
                [0.29, 0.28],
                10,
                LEAF,
                GOLD,
            );
            m.rod(
                p + X * sign * 0.45 - Y * 0.17,
                p - X * sign * 0.93 - Y * 0.17,
                0.146,
                LACQUER,
                WOOD,
            );
        }
        for z in [-6.36, 6.36] {
            lamp(m, V(1.92 * sign, 0.5, z), 1.54, true);
        }
    }
    for i in 0..11 {
        let z = -3.3 + i as f32 * 0.66;
        m.rod(
            V(-1.47, curve(z) - 0.265, z),
            V(1.47, curve(z) - 0.265, z),
            0.094,
            0x4e2422,
            WOOD,
        );
    }
}

pub(super) fn gate(m: &mut Mesh) {
    let root = V(0., 0.5, -8.73);
    for sign in [-1., 1.] {
        let foot = root + X * (sign * 2.13);
        m.taper(foot, foot + Y * 4.72, [0.316, 0.235], 16, 0xca3324, WOOD);
        for (height, r, width, c, kind) in [
            (0., 0.405, 0.227, 0x484950, STONE),
            (0.227, 0.35, 0.48, EBONY, 19.),
            (0.702, 0.354, 0.057, LEAF, GOLD),
            (0.759, 0.361, 0.081, EBONY, WOOD),
            (3.42, 0.311, 0.08, LEAF, GOLD),
            (4.26, 0.418, 0.19, LACQUER, WOOD),
        ] {
            m.taper(
                foot + Y * height,
                foot + Y * (height + width),
                [r, r],
                14,
                c,
                kind,
            );
        }
        let end = foot + Y * 4.1 + X * sign * 0.86;
        m.rod(end, end - Y * 0.27, 0.02, LEAF, GOLD);
        m.stone(end - Y * 0.54, V(0.207, 0.32, 0.207), 11, 0xff8134, 18.);
        m.light(end - Y * 0.55, 3.7, 0xff7131, 2.68);
        m.rod(end - Y * 0.87, end - Y * 1.27, 0.046, 0xab2517, CLOTH);
        for h in [0.28, 0.81] {
            m.rod(end - Y * h, end - Y * (h + 0.085), 0.14, EBONY, 19.);
        }
    }
    for (y, w, h, d, c, k) in [
        (3.74, 6.53, 0.356, 0.38, VERMILION, WOOD),
        (4.47, 7.09, 0.34, 0.54, LACQUER, WOOD),
        (4.66, 7.56, 0.075, 0.77, LEAF, GOLD),
    ] {
        m.block(root + Y * y, V(w, h, d), c, k);
    }
    shrine::eaves(m, root + Y * 4.74, X, Z, 4.15);
    shrine::ribbon(m, root + Y * 3.53 + Z * 0.289, X, Z, 2.04);
    m.block(
        root + Y * 4.14 + Z * 0.411,
        V(0.93, 1.05, 0.179),
        LEAF,
        GOLD,
    );
    m.block(
        root + Y * 4.14 + Z * 0.49,
        V(0.82, 0.93, 0.06),
        0x0b3743,
        19.,
    );
    m.halo(root + Y * 4.14 + Z * 0.54, X, Y, 0.258, 0xffd179, GOLD);
    let centre = root + Y * 4.14 + Z * 0.547;
    m.quad(
        [
            centre - Y * 0.204,
            centre + X * 0.12,
            centre + Y * 0.204,
            centre - X * 0.12,
        ],
        Z,
        0x7effd8,
        GLOW,
    );
    for x in -6..=6 {
        let p = V(x as f32 * 0.635, 0.5, -12.73);
        m.block(p + Y * 1.38, V(0.62, 2.76, 0.45), 0x8b3429, WOOD);
        m.block(
            p + Y * 1.39 + Z * 0.23,
            V(0.55, 2.48, 0.046),
            0xf7c58b,
            if x % 3 == 0 { 18. } else { STONE },
        );
        for j in 1..4 {
            m.block(
                p + Y * 0.74 * j as f32 + Z * 0.266,
                V(0.627, 0.052, 0.067),
                0x8f3126,
                WOOD,
            );
        }
    }
    shrine::eaves(m, V(0., 3.27, -12.73), X, Z, 4.75);
}

pub(super) fn float(m: &mut Mesh, p: V, d: V, complete: bool, wake: bool) {
    let side = d.cross(Y);
    let hue = if complete { 0x68e6c4 } else { 0xff982f };
    let paper = V::rgb(hue);
    let low = p - Y * 0.046;
    m.box_axes(
        low - Y * 0.04,
        d * 0.389,
        Y * 0.098,
        side * 0.389,
        0x72362c,
        WOOD,
    );
    m.box_axes(
        low + Y * 0.006,
        d * 0.36,
        Y * 0.018,
        side * 0.36,
        0xe39b42,
        GOLD,
    );
    m.box_axes(
        low + Y * 0.31,
        d * 0.31,
        Y * 0.033,
        side * 0.31,
        0x581c16,
        WOOD,
    );
    m.box_axes(
        low + Y * 0.328,
        d * 0.28,
        Y * 0.013,
        side * 0.28,
        LEAF,
        GOLD,
    );
    let core = low + Y * 0.156;
    for j in 0..4 {
        let n = d.offset(TAU * j as f32 / 4.);
        let x = Y.cross(n);
        let pivot = core + n * 0.132;
        let [a, b, c, e] = [
            pivot - x * 0.132 - Y * 0.15,
            pivot + x * 0.132 - Y * 0.15,
            pivot + x * 0.132 + Y * 0.15,
            pivot - x * 0.132 + Y * 0.15,
        ];
        for (u, v) in [(a, b), (b, c), (c, e), (e, a)] {
            m.vertex(u, n, paper * 0.7, 18.);
            m.vertex(v, n, paper * 0.7, 18.);
            m.vertex(pivot, n, paper.blend(V::rgb(0xfffad7), 0.57) * 1.13, 18.);
        }
        m.rod(a, e, 0.012, 0x52271d, WOOD);
        let mark = pivot + n * 0.004;
        m.quad(
            [
                mark - Y * 0.072,
                mark + x * 0.044,
                mark + Y * 0.072,
                mark - x * 0.044,
            ],
            n,
            if complete { 0x14817a } else { 0xb63922 },
            18.,
        );
        let dot = mark + n * 0.003;
        m.quad(
            [
                dot - Y * 0.046,
                dot + x * 0.022,
                dot + Y * 0.046,
                dot - x * 0.022,
            ],
            n,
            0xffde82,
            18.,
        );
    }
    if wake {
        m.light(core, 1.36, hue, 0.76);
    }
}

fn isle(m: &mut Mesh, p: V) {
    for a in [-1., 1.] {
        for b in [-1., 1.] {
            let q = p + V(1.54 * a, 0., 1.54 * b);
            let scale = if a < 0. { 1.99 } else { 0.98 };
            lamp(m, q, scale, a < 0.);
            for i in 0..9 {
                let d = X.offset(i as f32 * TAU / 9.);
                let q = q + d * (0.16 * scale + 0.21);
                m.stone(q, V(0.19, 0.061, 0.14), 7, 0x829643, TURF);
                grove::spray(
                    m,
                    q,
                    d * 0.215 + Y * 0.22,
                    d.cross(Y) * 0.089,
                    V::rgb(0x184743),
                    V::rgb(0x94ca49),
                    11.,
                );
            }
        }
    }
    for side in [X, -X, Z, -Z] {
        let across = Y.cross(side);
        let mouth = p + side * 2.013;
        m.box_axes(
            mouth - Y * 0.119,
            across * 0.95,
            Y * 0.37,
            side * 0.391,
            0x183d4c,
            19.,
        );
        for sign in [-1., 1.] {
            let point = mouth + across * (sign * 0.409);
            m.box_axes(
                point - Y * 0.096,
                across * 0.098,
                Y * 0.36,
                side * 0.44,
                0xffb849,
                GOLD,
            );
            m.stone(point + Y * 0.109, V(0.091, 0.119, 0.091), 8, 0x60d1c5, 19.);
        }
        let sample = |i: u32, j: u32| {
            let u = i as f32 / 10.;
            let v = j as f32 / 9.;
            let mid = mouth + side * (0.202 + 0.4 * v) - Y * (0.051 + 0.52 * v * v);
            let p = mid + across * ((u - 0.5) * (0.69 + 0.17 * v));
            (
                p,
                (Y * 0.43 + side * v).unit(),
                V(u, 2. * (u - 0.5).abs(), v),
            )
        };
        for i in 0..10 {
            for j in 0..9 {
                for (v, n, c) in [
                    sample(i, j),
                    sample(i + 1, j),
                    sample(i + 1, j + 1),
                    sample(i, j),
                    sample(i + 1, j + 1),
                    sample(i, j + 1),
                ] {
                    m.vertex(v, n, c, 13.);
                }
            }
        }
    }
    for j in 0..16 {
        let d = Z.offset(j as f32 * TAU / 16.);
        let centre = p + Y * 0.014;
        let tip = centre + d * 1.42;
        let middle = centre + d * 0.81;
        for side in [-1., 1.] {
            let wing = middle + Y.cross(d) * (0.143 * side);
            m.tri(
                [centre, wing, tip],
                Y,
                if j % 2 == 0 { 0x007572 } else { 0xe8762d },
                19.,
            );
            m.rod(wing, tip, 0.017, LEAF, GOLD);
        }
    }
}
