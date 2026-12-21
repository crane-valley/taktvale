use crate::{math::*, mesh::*};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grade {
    Base,
    Middle,
    Fine,
    Native,
}

const BARK: f32 = 12.;
const LEAF: f32 = 11.;
const PETAL: f32 = 15.;

pub(crate) fn spray(m: &mut Mesh, at: V, head: V, side: V, dark: V, light: V, kind: f32) {
    let n = (head.cross(side) + Y * (head.length() * side.length() * 0.9)).unit();
    let b = at + head * 0.52;
    m.vertex(at, n, dark, kind);
    m.vertex(b - side, n, dark.blend(light, 0.58), kind);
    m.vertex(b + side, n, dark.blend(light, 0.79), kind);
    m.vertex(b + side, n, dark.blend(light, 0.79), kind);
    m.vertex(b - side, n, dark.blend(light, 0.58), kind);
    m.vertex(at + head, n, light, kind);
}

pub(crate) fn bough(m: &mut Mesh, line: &[(V, f32)], sides: usize, tint: u32) {
    let mut prev = Vec::new();
    let mut last = (Y, Z);
    for (i, &(p, r)) in line.iter().enumerate() {
        let v = line[(i + 1).min(line.len() - 1)].0 - line[i.saturating_sub(1)].0;
        let axis = v.unit();
        let mut l = last.1.cross(axis);
        if l.length() < 0.1 {
            l = X.cross(axis);
        }
        let l = l.unit();
        let b = axis.cross(l);
        let mut ring = Vec::with_capacity(sides);
        for k in 0..sides {
            let a = TAU * k as f32 / sides as f32;
            let rad = l * a.cos() + b * a.sin();
            let grey = (0.87 + 0.10 * (a * 3. + i as f32 * 0.36).sin())
                * (0.78 + 0.22 * i as f32 / (line.len() - 1) as f32);
            ring.push((
                p + rad * r * (1. + 0.085 * (a * 5. + i as f32 * 0.84).sin()),
                rad,
                V::rgb(tint) * grey,
            ));
        }
        if !prev.is_empty() {
            for k in 0..sides {
                let j = (k + 1) % sides;
                for (q, n, c) in [prev[k], prev[j], ring[k], ring[k], prev[j], ring[j]] {
                    m.vertex(q, n, c, BARK)
                }
            }
        }
        prev = ring;
        last = (axis, b);
    }
}

#[cfg(not(fir_creek_standalone))]
pub fn pine(m: &mut Mesh, p: V, h: f32) {
    m.patch(h * 0.091, |m, grade| needles(m, p, h, grade))
}
#[cfg(not(fir_creek_standalone))]
fn needles(m: &mut Mesh, p: V, h: f32, grade: Grade) {
    let mut rng = Noise::seed((p.0.to_bits() ^ p.2.to_bits()).wrapping_add(h.to_bits()));
    let tilt = X.offset(rng.next() * TAU) * rng.between(0.004, 0.064);
    let axis = (Y + tilt) * h;
    let trunk = |t: f32| p + axis * t + tilt * (h * (t * 4.).sin() * 0.34);
    bough(
        m,
        &[
            (trunk(-0.05), h * 0.048),
            (trunk(0.21), h * 0.026),
            (trunk(0.71), h * 0.013),
            (trunk(1.), 0.01),
        ],
        7,
        0x71452b,
    );
    let base = V::rgb(rng.choice(&[0x134348, 0x124537, 0x225041, 0x235044]));
    let tip = V::rgb(rng.choice(&[0x70aa57, 0x70a77a, 0x8aa85a, 0x638e6c]));
    let lean = grade == Grade::Base
        || grade == Grade::Middle
        || (grade == Grade::Native && crate::lighting::get().lean);
    let detail = if grade == Grade::Base {
        8
    } else if grade == Grade::Middle {
        13
    } else if lean {
        9
    } else if h > 3. {
        19
    } else {
        10
    };
    for layer in 0..detail {
        let z = (layer as f32 + 0.5) / detail as f32;
        let t = 0.085 + z * 0.89;
        let radius = h * (0.228 - 0.182 * z.powf(1.44)) * (0.89 + 0.11 * (23. * z).sin());
        let origin = trunk(t);
        let n = if grade == Grade::Base {
            5
        } else if grade == Grade::Middle {
            8
        } else if lean {
            7
        } else if h > 3. {
            10
        } else {
            8
        };
        for k in 0..n {
            let a = TAU * k as f32 / n as f32 + layer as f32 * 2.391;
            let dir = X.offset(a);
            let side = dir.cross(Y);
            let r = radius * rng.between(0.68, 1.22);
            let root = origin + Y * (h * rng.between(-0.008, 0.022));
            let end =
                root + dir * r - Y * r * rng.between(0.08, 0.39) + Y * (z * z * z * h * 0.019);
            let c = base.blend(tip, 0.06 + 0.52 * z + rng.between(0., 0.24));
            let top = root + Y * h * (if lean { 0.183 } else { 0.089 - 0.036 * z });
            let nrm = (Y + dir * 0.8).unit();
            for (pt, col) in [
                (top, c * 1.21),
                (root + side * r * 0.42, base),
                (end, c),
                (top, c * 1.21),
                (end, c),
                (root - side * r * 0.42, base),
            ] {
                m.vertex(pt, nrm, col, LEAF);
            }
            if !lean && (h > 3. || grade == Grade::Fine) {
                for s in [-1., 1.] {
                    let q = root.blend(end, 0.269);
                    spray(
                        m,
                        q,
                        (dir * 0.81 + side * (s * 0.28) + Y * rng.between(-0.27, 0.12)) * r,
                        side * r * 0.184,
                        c * 0.77,
                        c * 1.18,
                        LEAF,
                    );
                    spray(
                        m,
                        root.blend(end, 0.66),
                        (dir * 0.48 + side * (s * 0.16) + Y * rng.between(-0.34, 0.09)) * r,
                        side * r * 0.11,
                        c * 0.74,
                        c * 1.17,
                        LEAF,
                    );
                }
            }
        }
    }
}

#[cfg(not(fir_creek_standalone))]
fn leaves(m: &mut Mesh, p: V, r: f32, rng: &mut Noise, colours: [V; 3], grade: Grade) {
    let [dark, mid, tip] = colours;
    let lean = grade == Grade::Base
        || grade == Grade::Middle
        || (grade == Grade::Native && crate::lighting::get().lean);
    for j in 0..59 {
        let t = rng.between(-0.67, 0.9);
        let a = j as f32 * 2.39996;
        let d = Z.offset(a);
        let side = d.cross(Y);
        let u = (1. - t * t).sqrt() * rng.between(0.24, 1.);
        let q = p + (d * u + Y * (t * 0.68 - 0.12 * u)) * r;
        let shade = (0.48 + t * 0.38 + rng.between(-0.15, 0.25)).clamp(0., 1.);
        let body = if shade < 0.5 {
            dark.blend(mid, shade * 2.)
        } else {
            mid.blend(tip, 2. * shade - 1.)
        };
        let v = (d * 0.67 + Y * rng.between(-0.42, 0.54)) * r;
        let w = side * r * rng.between(0.125, 0.354);
        if !lean || j % (if grade == Grade::Base { 4 } else { 2 }) == 0 {
            let extent = match grade {
                Grade::Base => 1.61,
                Grade::Middle => 1.23,
                _ => 1.,
            };
            spray(
                m,
                q - v * (0.5 * extent),
                v * extent,
                w * extent,
                body * 0.71,
                body * 1.21,
                LEAF,
            );
        }
        let size = r * rng.between(0.075, 0.182);
        let end = q + v * 0.37;
        for k in [-1., 1.] {
            let point = end + (d + side * k * 0.68 + Y * rng.between(-0.36, 0.96)) * size * 1.47;
            if lean {
                continue;
            }
            let n = (Y + d * 0.51).unit();
            m.vertex(q, n, body * 0.88, LEAF);
            m.vertex(end + side * (size * k), n, body, LEAF);
            m.vertex(point, n, body * 1.26, LEAF);
        }
    }
}

#[cfg(not(fir_creek_standalone))]
pub fn maple(m: &mut Mesh, p: V, rng: &mut Noise, h: f32) {
    let seed = rng.clone();
    m.patch(h * 0.078, |m, grade| {
        *rng = seed.clone();
        crown(m, p, rng, h, grade)
    });
}
#[cfg(not(fir_creek_standalone))]
fn crown(m: &mut Mesh, p: V, rng: &mut Noise, h: f32, grade: Grade) {
    let dir = X.offset(rng.next() * TAU);
    let side = dir.cross(Y);
    let trunk = |t: f32| {
        p + (Y * t + dir * (t * 0.17 + (t * 8.5).sin() * 0.044) + side * ((t * 9.).cos() * 0.046))
            * h
    };
    let wood = 0x754934;
    bough(
        m,
        &[
            (trunk(-0.05), h * 0.073),
            (trunk(0.032), h * 0.057),
            (trunk(0.18), h * 0.038),
            (trunk(0.32), h * 0.031),
            (trunk(0.52), h * 0.023),
            (trunk(0.7), h * 0.014),
            (trunk(0.88), h * 0.004),
        ],
        9,
        wood,
    );
    for k in 0..7 {
        let d = dir.offset(TAU * k as f32 / 7.);
        let foot = trunk(0.) + d * h * 0.131 - Y * 0.08;
        bough(
            m,
            &[
                (trunk(0.128), h * 0.028),
                (trunk(0.019) + d * h * 0.052, h * 0.028),
                (foot, h * 0.012),
            ],
            5,
            wood,
        );
    }
    let palette = match rng.next() {
        n if n < 0.40 => [0x7b1027, 0xcd2a24, 0xff8040],
        n if n < 0.70 => [0x9a2312, 0xf87219, 0xffcc44],
        n if n < 0.86 => [0x87352a, 0xe79c26, 0xffe760],
        _ => [0x114236, 0x467330, 0xb8cb4c],
    }
    .map(V::rgb);
    for j in 0..11 {
        let t = j as f32 / 11.;
        let root = trunk(0.24 + 0.57 * t);
        let d = dir.offset(j as f32 * 2.38);
        let across = d.cross(Y);
        let spread = h * (0.34 - 0.218 * t) * rng.between(0.83, 1.22);
        let elbow = root + d * (spread * 0.34) + Y * (h * 0.103);
        let fork =
            elbow + d * (spread * 0.34) + Y * rng.between(-0.023, 0.061) * h + across * 0.061 * h;
        let end = fork + d * spread * 0.37 + Y * h * rng.between(0.062, 0.173);
        bough(
            m,
            &[
                (root, h * 0.024),
                (elbow, h * 0.019),
                (fork, h * 0.014),
                (end, h * 0.004),
            ],
            6,
            wood,
        );
        let cluster = h * rng.between(0.11, 0.174);
        leaves(m, end, cluster, rng, palette, grade);
        for sign in [-1., 1.] {
            let bud = fork
                + across * h * sign * rng.between(0.066, 0.143)
                + d * h * 0.062
                + Y * h * rng.between(0.032, 0.171);
            bough(
                m,
                &[
                    (fork, h * 0.012),
                    (bud - Y * 0.20, h * 0.007),
                    (bud, h * 0.003),
                ],
                4,
                wood,
            );
            leaves(
                m,
                bud,
                cluster * rng.between(0.59, 0.94),
                rng,
                palette,
                grade,
            );
        }
    }
}

pub fn tuft(m: &mut Mesh, p: V, r: &mut Noise, size: f32) {
    let bottom = V::rgb(0x234529);
    let tip = V::rgb(r.choice(&[0x93c54b, 0xb5c85b, 0x6baf49, 0xf4ce57, 0x79b060]));
    for i in 0..6 {
        let d = X.offset(i as f32 * 2.4 + r.next());
        let w = d.cross(Y) * r.between(0.011, 0.026) * size;
        let foot = p + d * 0.096 * size;
        let h = r.between(0.139, 0.358) * size;
        let q = foot + Y * h * 0.54 + d * h * 0.13;
        let top = foot + d * h * r.between(0.38, 0.93) + Y * h;
        let n = (Y * 1.31 + d).unit();
        for (v, col) in [
            (foot - w, bottom),
            (foot + w, bottom),
            (q + w * 0.72, tip * 0.77),
            (foot - w, bottom),
            (q + w * 0.72, tip * 0.77),
            (q - w * 0.72, tip * 0.77),
            (q - w * 0.72, tip * 0.77),
            (q + w * 0.72, tip * 0.77),
            (top, tip),
        ] {
            m.vertex(v, n, col, PLANT);
        }
    }
}
pub fn wildflower(m: &mut Mesh, p: V, r: &mut Noise, size: f32) {
    let h = size * r.between(0.19, 0.48);
    let top = p + Y * h + X * h * r.between(-0.3, 0.3);
    let col = r.choice(&[0xfaf1c8, 0xf79b3b, 0xffcd35, 0xe8c4fa, 0xfc8097]);
    m.tri([p - X * 0.012, p + X * 0.012, top], Y, 0x71a641, PLANT);
    let petal = V::rgb(col);
    for i in 0..6 {
        let d = Z.offset(TAU * i as f32 / 6.);
        spray(
            m,
            top,
            (d + Y * 0.47) * size * 0.058,
            d.cross(Y) * 0.021 * size,
            petal * 0.81,
            petal * 1.1,
            PETAL,
        );
    }
    m.tri(
        [
            top - Z * 0.021 - X * 0.012,
            top + Z * 0.033,
            top + X * 0.031,
        ],
        Y,
        0xffb912,
        PETAL,
    );
}
pub fn border(m: &mut Mesh, p: V, r: &mut Noise) {
    let tone = r.choice(&[0x6955b5, 0x9f79df, 0xe79ce4, 0xf8f0c1]);
    for _ in 0..12 {
        let q = p + V(r.between(-0.52, 0.52), 0., r.between(-0.43, 0.43));
        let h = r.between(0.19, 0.66);
        let d = X.offset(r.next() * TAU);
        let top = q + Y * h + d * h * 0.23;
        m.tri([q - d * 0.02, q + d * 0.02, top], Y, 0x458142, PLANT);
        for j in 0..5 {
            let a = d.offset(j as f32 * 2.4);
            let v = q.blend(top, 0.56 + 0.09 * j as f32);
            spray(
                m,
                v,
                (Y + a) * 0.065,
                a.cross(Y) * 0.044,
                V::rgb(tone) * 0.77,
                V::rgb(tone) * 1.17,
                PETAL,
            );
        }
        tuft(m, q, r, 1.);
    }
}
