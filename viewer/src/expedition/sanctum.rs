use crate::{math::*, mesh::*, stream::Grade};
use std::f32::consts::TAU;

const VERDIGRIS: u32 = 0x275a58;
const INK: u32 = 0x213139;
const BRASS: u32 = 0xdea35b;
const EDGE: u32 = 0xffd493;
const JADE: u32 = 0x469887;
const PORCELAIN: u32 = 0xf0e2c2;
const LACQUER: u32 = 0xa43725;

fn slab(m: &mut Mesh, p: V, extent: V, c: u32, material: f32) {
    let x = extent.0 * 0.5;
    let z = extent.2 * 0.5;
    let h = extent.1 * 0.5;
    let cut = (x.min(z) * 0.26).min(0.155);
    let bevel = cut.min(h * 0.36).min(0.033);
    let rim = |i: usize, inset: f32, y: f32| {
        let a = x - inset;
        let b = z - inset;
        let (u, v) = [
            (-a + cut, -b),
            (a - cut, -b),
            (a, -b + cut),
            (a, b - cut),
            (a - cut, b),
            (-a + cut, b),
            (-a, b - cut),
            (-a, -b + cut),
        ][i % 8];
        p + V(u, y, v)
    };
    for i in 0..8 {
        let n = Y.cross(rim(i + 1, 0., 0.) - rim(i, 0., 0.)).unit();
        let a = rim(i, 0., h - bevel);
        let b = rim(i + 1, 0., h - bevel);
        let d = rim(i + 1, bevel, h);
        let e = rim(i, bevel, h);
        m.quad([rim(i, 0., -h), rim(i + 1, 0., -h), b, a], n, c, material);
        m.quad([a, b, d, e], n + Y, c, material);
        m.tri([p + Y * h, d, e], Y, c, material);
        m.tri(
            [p - Y * h, rim(i, 0., -h), rim(i + 1, 0., -h)],
            -Y,
            c,
            material,
        );
    }
}
fn lozenge(m: &mut Mesh, p: V, axis: V, up: V, c: u32, mat: f32) {
    let n = axis.cross(up).unit();
    let tip = p + n * axis.length().min(0.19) * 0.115;
    for (a, b) in [(axis, up), (up, -axis), (-axis, -up), (-up, axis)] {
        m.tri([p + a, p + b, tip], n, c, mat);
    }
}
fn panels(m: &mut Mesh, base: V, half: V, h: f32, tall: bool, grade: Grade) {
    for front in [X, -X, Z, -Z] {
        let side = Y.cross(front);
        let reach = front.dot(half).abs();
        let a = side.dot(half).abs() - 0.18;
        let at = base + front * (reach + 0.003);
        let slots = (a * 1.65).round().max(1.) as usize;
        let span = 2. * a / slots as f32;
        for i in 0..slots {
            let p = at + side * (span * (i as f32 + 0.5) - a);
            let w = span * 0.48;
            let hub = p + front * 0.046;
            m.box_axes(
                p,
                side * w * 1.98,
                Y * h,
                front * 0.027,
                if tall { 0x68311f } else { INK },
                if tall { WOOD } else { STONE },
            );
            m.box_axes(
                p + front * 0.014,
                side * w * 1.81,
                Y * h * 0.90,
                front * 0.03,
                if tall { LACQUER } else { VERDIGRIS },
                if tall { WOOD } else { 19. },
            );
            let diamond = w.min(h * 0.62) * 0.67;
            lozenge(m, hub, side * diamond, Y * diamond * 1.19, BRASS, GOLD);
            lozenge(
                m,
                hub + front * 0.009,
                side * diamond * 0.78,
                Y * diamond * 0.941,
                INK,
                19.,
            );
            lozenge(
                m,
                hub + front * 0.023,
                side * diamond * 0.31,
                Y * diamond * 0.54,
                if tall { 0xffb650 } else { JADE },
                if tall { 18. } else { GOLD },
            );
            if grade == Grade::Base {
                continue;
            }
            for sign in [-1., 1.] {
                m.box_axes(
                    p + side * w * sign * 0.91 + front * 0.023,
                    side * 0.029,
                    Y * h * 0.92,
                    front * 0.043,
                    BRASS,
                    GOLD,
                );
                for i in [-1., 1.] {
                    let corner = p + side * w * sign * 0.77 + Y * h * 0.37 * i + front * 0.041;
                    if matches!(grade, Grade::Fine | Grade::Native) {
                        m.stone(
                            corner + front * 0.014,
                            V(0.017, 0.024, 0.017),
                            5,
                            EDGE,
                            GOLD,
                        );
                        let q =
                            corner - side * w * sign * 0.117 - Y * i * (0.054 * h.min(1.) + 0.022);
                        lozenge(m, q - front * 0.004, side * 0.021, Y * 0.026, EDGE, GOLD);
                    }
                    m.box_axes(
                        corner - side * w * sign * 0.17,
                        side * w * 0.4,
                        Y * 0.028,
                        front * 0.022,
                        BRASS,
                        GOLD,
                    );
                    m.box_axes(
                        corner - Y * i * 0.042,
                        side * 0.038,
                        Y * 0.11,
                        front * 0.025,
                        BRASS,
                        GOLD,
                    );
                }
                if tall && h > 1.3 {
                    let end = hub + Y * sign * h * 0.36;
                    m.box_axes(
                        end - Y * sign * h * 0.094,
                        side * 0.018,
                        Y * h * 0.184,
                        front * 0.021,
                        EDGE,
                        GOLD,
                    );
                    lozenge(m, end, side * 0.052, Y * 0.091, EDGE, GOLD);
                    m.box_axes(
                        hub + side * w * sign * 0.39,
                        side * w * 0.18,
                        Y * h * 0.76,
                        front * 0.026,
                        0x8e2919,
                        WOOD,
                    );
                }
            }
        }
    }
}
pub fn masonry(m: &mut Mesh, lo: V, hi: V, platform: bool) {
    let base = V((lo.0 + hi.0) * 0.5, lo.1, (lo.2 + hi.2) * 0.5);
    let size = hi - lo;
    let h = size.1;
    let half = V(size.0 * 0.5, 0., size.2 * 0.5);
    let gate = !platform && size.0 <= 1.1 && h > 3.5;
    let lintel = !platform && h < 1.;
    if lintel {
        for (y, height, extend, c, kind) in [
            (0., h, 0., LACQUER, WOOD),
            (0.035, 0.045, 0.038, BRASS, GOLD),
            (h - 0.19, 0.145, 0.054, INK, WOOD),
        ] {
            slab(
                m,
                base + Y * (y + height * 0.5),
                half * 2. + V(extend, height, extend),
                c,
                kind,
            );
        }
        return;
    }
    m.patch(0.083, |m, grade| {
        let detail = !matches!(grade, Grade::Base);
        let layer = |m: &mut Mesh, y: f32, height: f32, extend: f32, c: u32, kind: f32| {
            slab(
                m,
                base + Y * (y + height * 0.5),
                half * 2. + V(extend, height, extend),
                c,
                kind,
            );
        };
        let cap = h.min(0.16);
        let foot = if gate { 0.45 } else { (h * 0.24).min(0.29) };
        layer(m, 0., foot, 0.028, 0x606660, STONE);
        layer(m, foot * 0.74, foot * 0.26, 0.046, 0xa09272, STONE);
        layer(
            m,
            foot,
            h - foot - cap,
            -0.016,
            if gate { LACQUER } else { VERDIGRIS },
            if gate { WOOD } else { STONE },
        );
        if h >= 0.75 {
            let band = if gate { 0.37 } else { 0.105 };
            let panel = h - foot - cap - band * 2.;
            for (y, c) in [(foot, BRASS), (h - cap - band, EDGE)] {
                layer(m, y, band, 0.027, INK, WOOD);
                layer(m, y + band * 0.33, (band * 0.28).min(0.049), 0.042, c, GOLD);
            }
            panels(
                m,
                base + Y * (foot + band + panel * 0.5),
                half,
                panel,
                gate,
                grade,
            );
        }
        layer(
            m,
            h - cap,
            cap,
            0.042,
            if platform { 0xd0c79f } else { 0x7c857d },
            if platform { PATH } else { STONE },
        );
        layer(m, h - cap + 0.012, 0.026, 0.062, BRASS, GOLD);
        if h > 1.4 && !gate {
            for y in [0.29 * h, 0.71 * h] {
                layer(m, y, 0.095, 0.057, 0x432b25, WOOD);
                layer(m, y + 0.023, 0.023, 0.064, BRASS, GOLD);
            }
        }
        if platform && detail {
            for front in [X, -X, Z, -Z] {
                let side = Y.cross(front);
                let r = front.dot(half).abs();
                let w = side.dot(half).abs();
                let line = base + Y * (h + 0.002) + front * (r - 0.13);
                m.box_axes(
                    line,
                    side * (2. * w - 0.46),
                    Y * 0.004,
                    front * 0.035,
                    0x926438,
                    GOLD,
                );
                m.box_axes(
                    line - front * 0.064,
                    side * (2. * w - 0.74),
                    Y * 0.004,
                    front * 0.014,
                    BRASS,
                    GOLD,
                );
                for i in [-1., 1.] {
                    let q = line + side * i * (w - 0.33) - front * 0.18;
                    lozenge(m, q + Y * 0.005, side * 0.103, -front * 0.103, BRASS, GOLD);
                    if grade == Grade::Fine {
                        lozenge(m, q + Y * 0.013, side * 0.064, -front * 0.064, INK, GOLD);
                        for j in 1..=3 {
                            let at = q - side * (i * (0.085 + j as f32 * 0.057));
                            lozenge(m, at + Y * 0.004, side * 0.019, -front * 0.046, BRASS, GOLD);
                        }
                    }
                }
            }
        }
    });
}

fn petal(m: &mut Mesh, p: V, axis: V, len: f32, w: f32, c: u32, mat: f32) {
    let shoulder = p + axis * len * 0.49 + Y * len * 0.08;
    let left = shoulder - axis.cross(Y).unit() * w;
    let right = shoulder + axis.cross(Y).unit() * w;
    let tip = p + axis * len + Y * len * 0.35;
    let ridge = shoulder + Y * w * 0.58;
    for (a, b) in [(p, left), (left, tip), (tip, right), (right, p)] {
        m.tri([a, b, ridge], Y, c, mat);
    }
}

pub fn lantern(m: &mut Mesh, p: V, t: f32, on: bool) {
    let c = if on { 0x67ffe6 } else { 0xffae3a };
    let pulse = 0.055 * (t * 3.7 + p.0).sin();
    let base = p - Y * 0.986;
    let peak = p + Y * pulse;
    m.light(peak, 4.25, c, if on { 2.25 } else { 1.68 } + pulse);
    m.feet.push((base, 0.72));
    for (y, h, r, b, tint, kind) in [
        (0., 0.053, 0.44, 0.41, INK, STONE),
        (0.052, 0.046, 0.41, 0.33, BRASS, GOLD),
        (0.094, 0.092, 0.294, 0.21, VERDIGRIS, 19.),
        (0.176, 0.11, 0.213, 0.323, INK, 19.),
        (0.281, 0.036, 0.327, 0.329, EDGE, GOLD),
        (0.312, 0.047, 0.29, 0.24, c, GLOW),
    ] {
        m.taper(base + Y * y, base + Y * (y + h), [r, b], 16, tint, kind);
    }
    for i in 0..12 {
        let d = Z.offset(i as f32 * TAU / 12.);
        petal(
            m,
            base + Y * 0.225 + d * 0.082,
            d + Y * 0.14,
            0.376,
            0.101,
            if i % 2 == 0 { JADE } else { VERDIGRIS },
            19.,
        );
        petal(
            m,
            base + Y * 0.292 + d * 0.176,
            d + Y * 0.53,
            0.164,
            0.05,
            BRASS,
            GOLD,
        );
        let point = base + d * 0.575 + Y * 0.014;
        lozenge(m, point, Y.cross(d) * 0.043, -d * 0.082, c, GLOW);
    }
    m.halo(base + Y * 0.013, X, Z, 0.724, BRASS, GOLD);
    m.halo(base + Y * 0.014, X, Z, 0.48, c, GLOW);
    let right = X.offset(t * 0.54 + p.2 * 0.32);
    let forward = right.cross(Y);
    let body = peak - Y * 0.061;
    let tail = body - forward * 0.36 + Y * 0.22;
    let neck = body + forward * 0.165 + Y * 0.035;
    let head = neck + forward * 0.071 + Y * 0.256;
    for sign in [-1., 1.] {
        let side = right * sign;
        let wing = body + side * 0.275 - forward * 0.096 + Y * (0.181 + 0.071 * (t * 3.7).sin());
        let tip = wing + side * 0.25 - forward * 0.179 + Y * (0.161 + 0.084 * (t * 3.7).sin());
        let fold = wing - forward * 0.172 - Y * 0.112;
        let breast = body + side * 0.105 - Y * 0.092;
        let keel = body - Y * 0.187 - forward * 0.049;
        m.tri([neck, breast, body], side, EDGE, GOLD);
        m.tri([breast, neck, keel], side, c, GLOW);
        m.tri([breast, tail, keel], side, BRASS, GOLD);
        m.tri([tail, breast, body], side, c, GLOW);
        m.tri([breast, wing, tip], Y, PORCELAIN, 19.);
        m.tri([breast, tip, fold], Y, if on { JADE } else { BRASS }, GOLD);
        m.tri([breast, fold, body - forward * 0.19], Y, c, GLOW);
        m.tri([body, neck, wing], Y, c, GLOW);
        m.tri([neck, wing, breast], Y, PORCELAIN, 19.);
        m.rod(tip, wing, 0.009, c, GLOW);
        m.tri(
            [neck, head, body + side * 0.039 + Y * 0.04],
            side,
            PORCELAIN,
            19.,
        );
    }
    m.taper(neck, head, [0.061, 0.038], 5, c, GLOW);
    m.stone(head, V(0.068, 0.065, 0.074), 7, PORCELAIN, 19.);
    m.stone(head + Y * 0.05, V(0.041, 0.022, 0.044), 7, LACQUER, WOOD);
    m.taper(
        head,
        head + forward * 0.191 - Y * 0.042,
        [0.033, 0.],
        5,
        INK,
        GOLD,
    );
    for sign in [-1., 1.] {
        m.stone(
            head + right * sign * 0.057 + forward * 0.021,
            V(0.012, 0.013, 0.013),
            6,
            INK,
            19.,
        );
    }
    for k in 0..9 {
        let a = (t * 0.32 + k as f32 / 9.).fract();
        let d = X.offset(t * 0.95 + 2.40 * k as f32);
        let q = peak + d * (0.52 + 0.17 * a) + Y * (a * 1.42 - 0.451);
        let size = (a * std::f32::consts::PI).sin() * 0.032;
        if size > 0.002 {
            m.stone(q, V(0.62, 1.6, 0.62) * size, 4, c, GLOW);
        }
    }
}
fn vine(m: &mut Mesh, start: V, normal: V, rng: &mut Noise) {
    let tangent = Y.cross(normal);
    let mut stem = start;
    let tint = V::rgb(rng.choice(&[0x578a38, 0x496f39, 0x60835a, 0x7b9042]));
    for k in 0..rng.between(7., 19.) as usize {
        let next = stem + tangent * rng.between(-0.046, 0.061) - Y * 0.089;
        m.taper(stem, next, [0.012, 0.010], 4, 0x504722, WOOD);
        let side = if k % 2 == 0 { 1. } else { -1. };
        let head = normal * 0.096 + tangent * side * rng.between(0.101, 0.214)
            - Y * rng.between(0.055, 0.138);
        let p = stem.blend(next, 0.473);
        crate::grove::spray(
            m,
            p,
            head,
            (Y + tangent * side * 0.38) * 0.082,
            tint * 0.61,
            tint * rng.between(0.84, 1.39),
            11.,
        );
        stem = next;
    }
}

pub fn garden_lights(m: &mut Mesh) {
    let mut rng = Noise::seed(0x601af6c1);
    for sign in [-1., 1.] {
        let a = V(4. + sign * 2.50, 4.379, -10.88);
        let b = a - X * sign * 0.981;
        m.rod(a, b, 0.047, INK, WOOD);
        m.rod(a - Y * 0.35, b + X * sign * 0.24, 0.032, BRASS, GOLD);
        let p = b - Y * 0.57;
        m.rod(b, p, 0.018, INK, WOOD);
        m.light(p, 4.65, 0xff842c, 3.15);
        m.stone(p, V(0.196, 0.303, 0.196), 12, 0xff992f, 18.);
        for k in 0..8 {
            let d = X.offset(k as f32 * TAU / 8.);
            let neck = p + d * 0.124;
            let equator = p + d * 0.202;
            for s in [1., -1.] {
                m.rod(neck + Y * s * 0.22, equator, 0.009, LACQUER, WOOD);
            }
        }
        for y in [-0.26, 0.22] {
            m.taper(
                p + Y * y,
                p + Y * (y + 0.054),
                [0.159, 0.154],
                10,
                INK,
                WOOD,
            );
            m.taper(
                p + Y * y,
                p + Y * (y + 0.012),
                [0.166, 0.167],
                10,
                BRASS,
                GOLD,
            );
        }
        m.rod(p - Y * 0.261, p - Y * 0.48, 0.012, BRASS, GOLD);
        m.taper(
            p - Y * 0.451,
            p - Y * 0.636,
            [0.029, 0.063],
            8,
            LACQUER,
            CLOTH,
        );
        m.stone(p - Y * 0.443, V(0.049, 0.067, 0.049), 8, JADE, 19.);
        for k in 0..4 {
            vine(
                m,
                a + V(sign * (0.17 + 0.112 * k as f32), 0.42, 0.489),
                Z,
                &mut rng,
            );
        }
    }
    for (x, h, z, w) in [
        (-7.5, 4., -6.5, 1.),
        (8., 2.25, 5., 1.),
        (8., 2.25, -3., 1.),
        (-9.5, 3., 6.5, 0.5),
    ] {
        for normal in [Z, X, -Z, -X] {
            let edge = V(x, h, z) + normal * (w + 0.086);
            for i in 0..4 {
                let l = w * (0.34 + i as f32 * 0.104) + rng.next() * 0.089;
                let top = edge + Y.cross(normal) * l;
                m.stone(top - normal * 0.096, V(0.15, 0.14, 0.15), 6, 0x6b8b39, TURF);
                vine(m, top, normal, &mut rng);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crane_changes_light_and_pose_while_retaining_contact() {
        let render = |t, on| {
            let mut m = Mesh::default();
            lantern(&mut m, Y, t, on);
            assert_eq!(m.feet.len(), 1);
            assert_eq!(m.lights.len(), 1);
            assert!(
                m.data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|v| f32::from_ne_bytes(*v).is_finite())
            );
            m
        };
        let unlit = render(1., false);
        let lit = render(1., true);
        let airborne = render(1.5, true);
        assert_eq!(lit.feet, airborne.feet);
        assert_ne!(lit.lights[0].tint, unlit.lights[0].tint);
        assert_ne!(lit.lights[0].at, airborne.lights[0].at);
        assert_ne!(lit.data, airborne.data);
        assert_eq!(lit.data, render(1., true).data);
    }
}
