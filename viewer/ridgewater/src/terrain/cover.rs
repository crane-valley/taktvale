//! Folded leaves with darker bases. Each tuft has a separate sampler so
//! a change in the number of leaves does not move its neighbours.
use super::*;
use meadow::radial;
use std::f32::consts::TAU;

const PETAL: f32 = 42.;

pub(super) fn spruce(m: &mut Mesh, tree: &Tree, rng: &mut Noise) {
    let p = tree.at;
    let h = tree.height;
    let close = p.dot(p) < 48. * 48.;
    let crown = radial(TAU * rng.next()) * h * 0.057;
    let radius = h * rng.between(0.138, 0.215);
    let dark = V::rgb(rng.choice(&[0x162c28, 0x21382d, 0x1b3333]));
    let mid = V::rgb(rng.choice(&[0x35634a, 0x385f4b, 0x345449, 0x496438]));
    let fresh = V::rgb(rng.choice(&[0x699456, 0x87994d, 0x799664, 0x8f9c70]));
    let tip = p + crown + Y * h;
    m.taper(p, tip, [h * 0.025, h * 0.002], 6, 0x514133, WOOD);
    let layers = if close { 11 } else { 8 };
    for j in 0..layers {
        let t = j as f32 / layers as f32;
        let u = 0.221 + 0.71 * t;
        let stem = p.blend(tip, u);
        let r = (1. - t * 0.89) * radius;
        let turn = TAU * rng.next();
        let count = if close { 9 } else { 7 };
        let width = if close { 0.42 } else { 0.56 };
        let inner = stem + Y * (h * (0.148 - 0.081 * t));
        let shade = dark.blend(mid, 0.6 * t);
        for k in 0..count {
            let axis = radial(turn + (k as f32 + rng.between(-0.16, 0.16)) * TAU / count as f32);
            let along = axis * r * rng.between(0.74, 1.15);
            let side = axis.cross(Y) * r * width;
            let end = stem + along - Y * r * rng.between(0.11, 0.46);
            let spine = stem.blend(end, 0.71) + Y * (0.15 * r);
            let light = mid.blend(fresh, (0.28 + t * 0.65) * rng.between(0.58, 1.));
            let edge = end + Y * (0.025 * r);
            for dir in [-1., 1.] {
                let wing = stem.blend(end, 0.62) + side * dir - Y * (0.18 * r);
                let n = (axis + Y * 0.82 + axis.cross(Y) * dir * 0.44).unit();
                for (pos, colour) in [
                    (inner, shade),
                    (wing, mid),
                    (spine, light),
                    (spine, light),
                    (wing, shade),
                    (edge, light),
                ] {
                    m.vertex(pos, n, colour, PLANT);
                }
                if close {
                    let a = wing.blend(spine, 0.44);
                    let fan = a + along * 0.36 + side * dir * 0.21 - Y * (0.192 * r);
                    for (pos, colour) in [(wing, shade), (spine, mid), (fan, light)] {
                        m.vertex(pos, n, colour, PLANT);
                    }
                }
            }
        }
    }
}

fn tuft(m: &mut Mesh, p: V, cut: bool, reed: bool, rng: &mut Noise) {
    let angle = TAU * rng.next();
    let size = rng.between(0.69, 1.27);
    let h = if reed { 0.56 } else { 0.215 } * size;
    let green = rng.choice(if reed {
        &[0x949836, 0x8c892c, 0x6c7136, 0xa48d41]
    } else {
        &[0x7b913c, 0x75893d, 0xa99e48, 0x617e28, 0x546c33]
    });
    let leaf = V::rgb(green);
    let gold = V::rgb(if reed { 0xd69442 } else { 0xc2b85b });
    let root = V::rgb(0x372b19).blend(leaf, 0.17);
    let blades = if reed {
        11
    } else if cut {
        5
    } else {
        8
    };
    for j in 0..blades {
        let a = radial(angle + j as f32 * 2.4);
        let w = a.cross(Y) * rng.between(0.010, 0.023) * size;
        let n = (a + Y * rng.between(0.16, 0.54)).unit();
        let height = h * rng.between(0.59, 1.28);
        let out = a * rng.between(0.055, if reed { 0.272 } else { 0.177 });
        let base = p + a * rng.between(0.026, 0.14) - Y * 0.059;
        let top = base + Y * height + out;
        let c = leaf.blend(gold, rng.between(0.12, 0.64));
        if cut && !reed {
            for (pos, colour) in [(base - w, root), (base + w, leaf * 0.77), (top, c)] {
                m.vertex(pos, n, colour, PLANT);
            }
        } else {
            let fold = base + out * 0.33 + Y * height * 0.64;
            let l = fold - w * 0.68;
            let r = fold + w * 0.68;
            for (pos, colour) in [
                (base - w, root),
                (base + w, root),
                (r, leaf),
                (base - w, root),
                (r, leaf),
                (l, leaf),
                (l, leaf),
                (r, leaf),
                (top, c),
            ] {
                m.vertex(pos, n, colour, PLANT);
            }
        }
        if reed && j == 0 && rng.next() < 0.37 {
            let head = top + out * 0.22 + Y * 0.13;
            m.taper(top - Y * 0.041, head, [0.016, 0.011], 4, 0xb97d32, PLANT);
            m.tri(
                [head - w * 0.72, head + w * 0.72, head + Y * 0.036],
                n,
                0xffd47a,
                PETAL,
            );
        }
    }
}

fn lupines(m: &mut Mesh, chart: Chart, p: V, rng: &mut Noise) {
    let petal = V::rgb(rng.choice(&[0x663694, 0x983a76, 0x7445a3, 0x774188]));
    let height = rng.between(0.43, 0.78);
    for j in 0..3 {
        let side = radial(j as f32 * 2.4 + rng.next());
        let base = p + side * rng.between(0.032, 0.175);
        let foot = V(base.0, chart.height(base.0, base.2) - 0.036, base.2);
        let top = foot + side * 0.091 + Y * (height * rng.between(0.64, 1.23));
        let width = side.cross(Y) * 0.009;
        m.quad(
            [
                foot - width,
                foot + width,
                top + width * 0.26,
                top - width * 0.26,
            ],
            side,
            0x64722b,
            PLANT,
        );
        for k in 0..21 {
            let t = k as f32 / 21.;
            let center = foot.blend(top, 0.37 + 0.59 * t);
            let out = radial(2.40 * k as f32 + j as f32);
            let r = 0.06 - 0.040 * t;
            let tangent = out.cross(Y) * r * 0.39;
            let a = center + out * r * 0.65;
            let tip = center + out * r + Y * 0.041;
            let n = (out + Y * 0.85).unit();
            let c = petal.blend(V::rgb(0xffd5e6), t * t * 0.46);
            for (pos, color) in [
                (center, c * 0.57),
                (a - tangent, c),
                (tip, c * 1.15),
                (center, c * 0.57),
                (tip, c * 1.15),
                (a + tangent, c),
            ] {
                m.vertex(pos, n, color, PETAL);
            }
        }
    }
}

pub(super) fn bank(m: &mut Mesh, chart: Chart) {
    for [x, z] in chart.tiles(4, 46) {
        let key = chart.key(x, z);
        let mut rng = Noise::seed(key ^ 0x59c3ee);
        for i in 0..110u32 {
            let u = x as f32 + rng.next() * 4.;
            let v = z as f32 + rng.next() * 4.;
            let d = u * u + v * v;
            if d > 46. * 46. || d > 30. * 30. && i >= 17 || d > 19. * 19. && i >= 49 {
                continue;
            }
            let site = chart.site(u.round() as i32, v.round() as i32);
            let shore = site.bank < 2.;
            let mut detail = Noise::seed(key ^ i.wrapping_mul(0x68e31da4));
            if site.trail < 0.94 + detail.next() * 0.43 {
                if i < 3 {
                    meadow::gravel(m, &chart, V(u, 0., v), false, &mut detail);
                }
                continue;
            }
            let p = V(u, chart.height(u, v), v);
            if p.1 < -0.066 {
                continue;
            }
            if i == 0 && (site.bank < 1.9 || site.bank > 8.3) {
                let r = detail.between(0.19, 0.85);
                meadow::rock(m, &chart, p, r, &mut detail);
            } else if i == 1 && site.bank > 4. && d < 26. * 26. {
                meadow::fern(m, &chart, p, &mut detail);
                meadow::flowers(m, &chart, p, &mut detail);
            } else if i == 4 && d < 20. * 20. && site.bank > 2.8 {
                meadow::fern(m, &chart, p, &mut detail);
            } else if i % 29 == 7 && d < 25. * 25. && site.bank > 1.65 {
                lupines(m, chart, p, &mut detail);
            } else if i % 23 == 3 && d < 24. * 24. && site.bank > 1.41 {
                meadow::flowers(m, &chart, p, &mut detail);
            } else {
                tuft(m, p, d > 20. * 20., shore, &mut detail);
            }
        }
    }
}
