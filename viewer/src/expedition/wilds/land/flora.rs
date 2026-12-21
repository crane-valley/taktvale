use super::*;
use std::f32::consts::TAU;

pub(super) fn pine(m: &mut Mesh, base: V, h: f32, rng: &mut Noise) {
    let lean = Z.offset(rng.next() * TAU) * h * 0.063;
    m.taper(
        base - Y * 0.34,
        base + lean + Y * h,
        [h * 0.035, 0.],
        6,
        0x694637,
        WOOD,
    );
    let gold = rng.next() < 0.18;
    let dark = if gold { 0x8a4725 } else { 0x164143 };
    let bright = if gold { 0xf8b952 } else { 0x57844f };
    let tone = rng.between(0.6, 1.);
    for layer in 0..6 {
        let q = layer as f32 * 0.165;
        let at = base + lean * (0.18 + q) + Y * (h * (0.135 + 0.135 * layer as f32));
        let top = at + Y * h * (0.255 - 0.079 * q);
        let radius = h * rng.between(0.19, 0.24) * (1. - q * 0.82);
        let bearing = rng.next() * TAU;
        let c = dye(dark, bright, 0.09 + q * tone);
        let point = |i: usize| {
            at + Z.offset((i % 9) as f32 * TAU / 9. + bearing)
                * radius
                * (1. - (i % 9 % 2) as f32 * 0.29)
                - Y * (i % 9 % 3) as f32 * h * 0.018
        };
        for i in 0..9 {
            let a = point(i);
            let b = point(i + 1);
            let n = ((a - at) + (b - at) + Y * radius).unit();
            let lit = c * rng.between(0.72, 1.12);
            m.vertex(a, n, lit, 4.);
            m.vertex(b, n, lit, 4.);
            m.vertex(top, n, c * 1.13, 4.);
            if layer < 5 {
                let ray = (a - at).unit();
                let head = ray * radius * 0.43 + Y * h * (0.022 - 0.01 * (i % 3) as f32);
                crate::grove::spray(
                    m,
                    a.blend(top, 0.22),
                    head,
                    n.cross(Y) * radius * 0.216,
                    lit * 0.71,
                    lit * 1.24,
                    4.,
                );
            }
            if layer < 4 {
                let f = (a + b) * 0.5;
                m.vertex(a, n, c, 4.);
                m.vertex(f + (f - at) * 0.28 - Y * h * 0.07, n, lit, 4.);
                m.vertex(f * 0.61 + top * 0.39, n, lit, 4.);
            }
        }
    }
}

pub(super) fn aspen(m: &mut Mesh, base: V, h: f32, rng: &mut Noise) {
    let lean = Z.offset(rng.next() * TAU) * h * 0.09;
    let fork = base + lean * 0.65 + Y * h * 0.49;
    let crown = base + lean + Y * h;
    m.taper(
        base - Y * 0.3,
        fork,
        [h * 0.03, h * 0.019],
        6,
        0xc3ad86,
        WOOD,
    );
    m.taper(fork, crown, [h * 0.021, 0.], 5, 0xd7bb90, WOOD);
    let palette = match (rng.next() * 4.) as u32 {
        0 => [0xbd4326, 0xef7830, 0xffb846],
        1 => [0xa8a631, 0xd7bf34, 0xfed259],
        _ => [0xc56d1e, 0xf59824, 0xffc53a],
    };
    for i in 0usize..5 {
        let dir = Z.offset(2.4 * i as f32 + rng.next());
        let at = fork + dir * h * (0.221 - 0.035 * i as f32) + Y * h * (0.07 + 0.084 * i as f32);
        m.taper(fork, at, [h * 0.012, 0.], 4, 0x71523d, WOOD);
        let r = h * rng.between(0.126, 0.20);
        let c = palette[i.div_ceil(2)];
        m.stone(at, V(r * 0.86, r * 0.81, r * 0.86), 4, c, 11.);
        let mut local = rng.clone();
        for j in 0..25 {
            let a = Z.offset(j as f32 * 2.4 + i as f32 * 0.763);
            let u = local.between(-0.84, 0.82);
            let d = a * (1. - u * u).sqrt() + Y * u;
            let root = at + d * r * 0.56;
            let end = d * r * local.between(0.47, 0.84) - Y * r * local.between(0.14, 0.33);
            let side = a.cross(Y) * r * local.between(0.19, 0.43);
            let lit = dye(c, 0xffdf62, (u + 1.) * 0.37);
            crate::grove::spray(m, root, end, side, V::rgb(c) * 0.74, lit, 11.);
        }
        for _ in 0..7 {
            let d = Z.offset(rng.next() * TAU);
            let a = at + Y * rng.between(-r * 0.48, r * 0.39);
            let p = a + d * r * 1.19;
            m.tri(
                [
                    p - Y * rng.between(0., r * 0.81),
                    a + X * r * 0.58,
                    a + Y * r * 0.42 - Z * r * 0.37,
                ],
                d + Y * 0.72,
                rng.choice(&palette),
                11.,
            );
        }
    }
}

pub(super) fn grove(m: &mut Mesh, chart: Chart, x: i32, z: i32) {
    let mut rng = Noise::seed(chart.hash(x, z));
    for i in 0..17 {
        let u = x as f32 + rng.next() * 32.;
        let v = z as f32 + rng.next() * 32.;
        let s = chart.site(u.round() as i32, v.round() as i32);
        if chart.reserved(u, v, 3.2) || s.bank < 1.3 || s.trail < 3. || s.bank < 12. && i > 5 {
            continue;
        }
        let at = V(u, chart.ground(u, v), v);
        let h = rng.between(4.3, 11.7);
        if i % 5 == 0 {
            aspen(m, at, h * 0.88, &mut rng);
        } else {
            pine(m, at, h, &mut rng);
        }
    }
    for i in 0..11 {
        let u = x as f32 + rng.next() * 32.;
        let v = z as f32 + rng.next() * 32.;
        let s = chart.site(u.round() as i32, v.round() as i32);
        if chart.reserved(u, v, 2.7) || s.trail < 2.1 {
            continue;
        }
        let at = V(u, chart.ground(u, v), v);
        let r = rng.between(0.31, 0.75) + s.y.clamp(0., 9.) * rng.between(0.07, 0.38);
        let c = rng.choice(&[0x85776b, 0x5b6766, 0x81817a, 0x646764]);
        let rise = if i < 3 && s.y > 4. { r * 2.1 } else { r * 0.83 };
        m.stone(at, V(r * 1.31, rise, r * 0.9), 6, c, 14.);
        if i % 3 == 0 {
            m.stone(
                at + X * r + Z * 0.53,
                V(r * 0.43, rise * 0.64, r * 0.48),
                5,
                0x70665c,
                14.,
            );
        }
    }
}

fn blades(m: &mut Mesh, at: V, h: f32, reed: bool, flower: bool, rng: &mut Noise) {
    let soil = V::rgb(if reed { 0x315644 } else { 0x50642e });
    let r = Z.offset(rng.next() * TAU);
    let c = if reed {
        0x91bc65
    } else {
        rng.choice(&[0xa6ba4b, 0x859d36, 0xe1c454, 0xb3c65f, 0x89bb5b])
    };
    for i in 0..5 {
        let u = r.offset(i as f32 * 1.2566);
        let s = u.cross(Y);
        let w = rng.between(0.014, 0.048);
        let a = at + u * 0.084;
        let top = a + Y * h * rng.between(0.52, 1.41) + u * h * (0.41 + i as f32 * 0.073);
        let n = (u + Y * 0.82).unit();
        m.vertex(a - s * w, n, soil, 4.);
        m.vertex(a + s * w, n, soil, 4.);
        m.vertex(top, n, V::rgb(c), 4.);
    }
    if flower {
        let peak = at + Y * (h * 1.16 + 0.12) + r * 0.035;
        let c = rng.choice(&[0xffefd2, 0xf1bc49, 0xfff6c4, 0xfffcff, 0xe8b6ea]);
        m.tri([at - X * 0.022, at + X * 0.022, peak], r, 0x708a43, 4.);
        for j in 0..5 {
            let u = r.offset(j as f32 * 1.2566);
            let axis = u.cross(Y);
            let tip = peak + u * 0.063 + Y * rng.between(0.01, 0.046);
            m.tri(
                [peak - Y * 0.008, tip - axis * 0.031, tip + axis * 0.031],
                Y,
                c,
                11.,
            );
        }
        m.tri(
            [
                peak + r * 0.026,
                peak + r.offset(2.1) * 0.026,
                peak + r.offset(4.2) * 0.026,
            ],
            Y,
            0xffac32,
            11.,
        );
    }
}
fn lupines(m: &mut Mesh, at: V, rng: &mut Noise) {
    let colour = rng.choice(&[0xc56da6, 0x7966c5, 0x5c69bf, 0x6c5faf]);
    for _ in 0..3 {
        let a = at + Z.offset(rng.next() * TAU) * rng.next() * 0.28;
        let axis = Y * rng.between(0.32, 0.71) + X * rng.between(-0.057, 0.057);
        m.tri([a - X * 0.018, a + X * 0.017, a + axis], Z, 0x517343, 4.);
        for j in 0..8 {
            let d = Z.offset(j as f32 * 2.406);
            let s = d.cross(Y) * 0.035;
            let p = a + axis * (0.46 + 0.069 * j as f32);
            let c = dye(colour, 0xffdfde, j as f32 * 0.10);
            let n = (d + Y * 0.5).unit();
            let root = p - Y * 0.018;
            let tip = p + d * 0.073 + Y * 0.042;
            let bell = p + d * 0.039 + Y * 0.018;
            for v in [root, bell + s, tip, tip, bell - s, root] {
                m.vertex(v, n, c, 11.);
            }
        }
    }
}
pub(super) fn field(chart: Chart, key: Coord, lean: bool) -> Mesh {
    let mut m = Mesh::default();
    let [x, z] = key.map(|i| i * PATCH);
    let mut rng = Noise::seed(chart.hash(x, z) ^ 0xd1b54a35);
    let n = if lean { 255 } else { 765 };
    for i in 0..n {
        let u = x as f32 + rng.next() * PATCH as f32;
        let v = z as f32 + rng.next() * PATCH as f32;
        let s = chart.site(u.round() as i32, v.round() as i32);
        let at = V(u, chart.ground(u, v), v);
        if i % 19 == 0 {
            let r = rng.between(0.035, 0.17);
            let c = rng.choice(&[0x88867a, 0xae9b80, 0x5f6658, 0xb5ab9c]);
            m.stone(at, V(1.6 * r, 0.63 * r, r), 4, c, 14.);
        }
        if chart.reserved(u, v, 0.) || at.1 < 0.02 || s.trail < 0.88 + rng.next() * 0.54 {
            continue;
        }
        let reed = s.bank < 1.75;
        let h = if reed {
            rng.between(0.32, 0.84)
        } else {
            rng.between(0.086, 0.36)
        };
        blades(&mut m, at - Y * 0.027, h, reed, i % 8 == 3, &mut rng);
        if i % 44 == 0 && !reed {
            lupines(&mut m, at, &mut rng);
        }
    }
    m
}
