use crate::{
    grove::{spray, tuft},
    math::*,
    mesh::*,
    stream::Grade,
};
use std::f32::consts::TAU;

fn plume(m: &mut Mesh, p: V, axis: V, h: f32, tint: u32, detail: bool) {
    let head = p + (Y + axis * 0.29) * h;
    let side = Y.cross(axis);
    let colour = V::rgb(tint);
    let bottom = V::rgb(0x2e5437);
    let light = V::rgb(0x91b94c);
    let stem = V::rgb(0x629137);
    for x in [axis, side] {
        for (q, c) in [
            (p - x * 0.008, bottom),
            (p + x * 0.008, bottom),
            (head, stem),
        ] {
            m.vertex(q, (axis + Y).unit(), c, PLANT);
        }
    }
    for i in 0..7 {
        let rad = axis.offset(i as f32 * 2.416);
        let right = rad.cross(Y);
        let t = i as f32 / 7.;
        if i < 4 {
            let q = p.blend(head, t * 0.71);
            let v = rad + Y * (0.58 + t * 2.);
            spray(
                m,
                q,
                v * h * (0.293 - t * 0.32),
                right * h * (0.073 - t * 0.061),
                bottom,
                light,
                PLANT,
            );
        }
        let q = p.blend(head, t * 0.41 + 0.61);
        let s = h * (0.132 - 0.072 * t);
        let end = (rad + Y * (0.32 + t)) * s;
        let dark = colour * (0.55 + t * 0.34);
        let edge = colour.blend(V::rgb(0xfff4df), 0.24 + t * 0.34);
        spray(m, q, end, right * s * 0.69, dark, edge, 15.);
        if detail {
            for sign in [-1., 1.] {
                let offset = (rad + right * sign * 0.79 + Y * t) * s;
                spray(
                    m,
                    q,
                    offset,
                    (-rad * sign + right) * s * 0.37,
                    dark,
                    edge,
                    15.,
                );
            }
        }
    }
}

fn fern(m: &mut Mesh, p: V, r: f32, basis: V, detail: bool) {
    let dark = V::rgb(0x164633);
    let tip = V::rgb(0x9fcb46);
    for k in 0..7 {
        let d = basis.offset(k as f32 * 2.4);
        let side = d.cross(Y);
        let l = r * (1. - k as f32 * 0.087);
        let arc = |t: f32| p + (d * t + Y * (1.84 * t - t * t * 1.32)) * l;
        let steps = if detail { 9 } else { 5 };
        for i in 0..steps {
            let t = i as f32 / steps as f32;
            let next = arc((i + 1) as f32 / steps as f32);
            let q = arc(t);
            let v = next - q;
            let c = dark.blend(tip, t * 0.84);
            let w = side * (l * 0.019);
            m.quad([q - w, q + w, next + w, next - w], Y, 0x658738, PLANT);
            for sign in [-1., 1.] {
                let reach = (1. - t * t) * 0.22 * l;
                let leaf = (side * sign + d * 0.36 + Y * (0.71 - t * 0.44)) * reach;
                let n = v.unit() * (l / (steps as f32) * 0.58);
                spray(m, q, leaf, n, c * 0.74, c.blend(tip, 0.41), PLANT);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Root {
    p: V,
    h: f32,
    id: u32,
}

fn patch(m: &mut Mesh, centre: V, seed: u32, plant: impl Fn(V) -> f32) {
    let mut r = Noise::seed(seed);
    let tint = r.choice(&[0xa474e1, 0x7f68cb, 0xd389dc, 0xefb79b, 0xfff6bc, 0xf6c343]);
    let mut shoots = Vec::new();
    for i in 0..102 {
        let p = centre + X * r.between(-0.994, 0.994) + Z * r.between(-0.994, 0.994);
        let density = plant(p);
        if density <= 0. {
            continue;
        }
        let s = (p.0 * 0.92 + p.2 * 1.04).sin() * 0.19 + (p.0 * 1.61 - p.2 * 0.73).sin() * 0.21;
        if s + 0.791 < r.next() {
            continue;
        }
        shoots.push(Root {
            p,
            h: density * r.between(0.67, 1.26) * (0.89 + s * 0.39),
            id: seed.wrapping_add(i * 2917),
        });
    }
    if shoots.is_empty() {
        return;
    }
    m.patch(0.119, |m, grade| {
        let (limit, plants, rich) = match grade {
            Grade::Base => (7, 1, false),
            Grade::Middle => (25, 3, false),
            Grade::Fine => (102, 10, true),
            Grade::Native if crate::lighting::get().lean => (12, 1, false),
            Grade::Native => (26, 3, true),
        };
        for (i, root) in shoots.iter().take(limit).enumerate() {
            let Root { p, h, id } = *root;
            let mut rng = Noise::seed(id);
            tuft(m, p, &mut rng, h * 0.82);
            if i >= plants {
                continue;
            }
            if i == 0 && seed % 5 < 2 {
                fern(m, p, (h * 0.39).min(0.56), X.offset(rng.next() * TAU), rich);
                continue;
            }
            let d = Z.offset(rng.next() * TAU);
            for k in 0..3 {
                let q = p + d.offset(k as f32 * 2.35) * 0.129;
                plume(
                    m,
                    q,
                    d.offset(k as f32 * 0.46),
                    h * rng.between(0.23, 0.53),
                    tint,
                    rich,
                );
            }
        }
    });
}
fn garden_scale(p: V) -> f32 {
    let V(x, _, z) = p;
    if ((x + 5.).abs() < 1.11 && (-2.22..9.61).contains(&z))
        || ((z + 1.).abs() < 1.13 && (-5.91..5.32).contains(&x))
        || ((x - 4.).abs() < 1.12 && (-12.03..0.15).contains(&z))
    {
        return 0.;
    }
    let edge = (x.abs() - 9.3).max(z.abs() - 11.4).clamp(0., 1.);
    0.78 + edge * 0.56
}

pub fn clear(p: V, footprints: &[(V, V)], pad: f32) -> bool {
    footprints
        .iter()
        .all(|(a, b)| p.0 < a.0 - pad || p.0 > b.0 + pad || p.2 < a.2 - pad || p.2 > b.2 + pad)
}

pub fn garden(m: &mut Mesh, footprints: &[(V, V)]) {
    for i in 0..12 {
        for j in 0..14 {
            let centre = V(2. * i as f32 - 11., 0., 2. * j as f32 - 13.);
            patch(m, centre, 0x9732ac1 ^ (i * 19291 + j * 179111), |p| {
                if clear(p, footprints, 0.31) {
                    garden_scale(p)
                } else {
                    0.
                }
            });
        }
    }
}
pub fn rim(m: &mut Mesh) {
    for i in 0..18 {
        for j in 0..18 {
            let centre = V(2. * i as f32 - 17., -0.015, 2. * j as f32 - 17.);
            if centre.length() < 13.23 {
                continue;
            }
            patch(m, centre, 0x1933ac1 ^ (i * 732891 + j * 179111), |p| {
                let r = p.length();
                if (14.86..19.8).contains(&r) && p.0.abs().max(p.2.abs()) < 16.93 {
                    1.21
                } else {
                    0.
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roots_respect_paving_and_the_pad_around_a_solid() {
        for p in [V(-5., 0., 5.), V(2., 0., -1.), V(4., 0., -7.)] {
            assert_eq!(garden_scale(p), 0.);
        }
        let footprints = [(V(-8., 0., 2.), V(-2., 0.25, 5.))];
        assert!(!clear(V(-7., 0., 4.), &footprints, 0.31));
        assert!(!clear(V(-8.25, 0., 3.), &footprints, 0.31));
        assert!(clear(V(-8.37, 0., 3.), &footprints, 0.31));
    }
}
