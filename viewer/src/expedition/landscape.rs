use crate::stream::Grade;
use crate::{grove, math::*, mesh::*};
use std::f32::consts::TAU;

const CLIFF: f32 = 14.;
const STREAM: f32 = 13.;

fn sample(x: i32, y: i32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841);
    v = (v ^ (v >> 15)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 16)).wrapping_mul(0x846ca68b);
    ((v ^ (v >> 16)) >> 8) as f32 / 16777216.
}

fn noise(p: V) -> f32 {
    let x = p.0.floor() as i32;
    let y = p.2.floor() as i32;
    let t = p.0 - x as f32;
    let u = p.2 - y as f32;
    let r = t * t * (3. - 2. * t);
    let s = u * u * (3. - 2. * u);
    let row = |k| sample(x, k) * (1. - r) + sample(x + 1, k) * r;
    row(y) * (1. - s) + row(y + 1) * s
}

type Sample = (V, V, V);

// Only interior centroids move. The parent edges remain bit-identical at every level.
fn facet(m: &mut Mesh, vertices: [Sample; 3], kind: f32, depth: u8, amplitude: f32) {
    if depth == 0 {
        for (p, n, c) in vertices {
            m.vertex(p, n, c, kind);
        }
        return;
    }
    let [a, b, c] = vertices;
    let n = (a.1 + b.1 + c.1).unit();
    let centre = (a.0 + b.0 + c.0) * (1. / 3.);
    let v = noise(
        (centre + X * centre.1 * 0.306 + Z * centre.1 * 0.573) * (1.071 / amplitude.max(0.17)),
    ) * 2.
        - 1.;
    let point = centre + n * v * amplitude;
    let mut raised = (b.0 - a.0).cross(c.0 - a.0).unit();
    if raised.dot(n) < 0. {
        raised = -raised;
    }
    let normal = n.blend(raised, 0.59).unit();
    let tint = (a.2 + b.2 + c.2) * ((1. + v * 0.193) / 3.);
    let p = (point, normal, tint);
    for child in [[a, b, p], [b, c, p], [c, a, p]] {
        facet(m, child, kind, depth - 1, amplitude * 0.30);
    }
}

fn mountains(m: &mut Mesh, focus: V) {
    const SECTORS: usize = 390;
    const ROWS: usize = 31;
    let local = |j: usize, k: usize| {
        let d = Z.offset((k % SECTORS) as f32 * TAU / SECTORS as f32);
        let p = d * (64. + j as f32 * 4.);
        let q = p + X * ((noise(p * 0.043) - 0.5) * 9.6);
        let mut height = 0.;
        let mut freq = 0.019;
        let mut amp = 1.;
        for _ in 0..5 {
            let edge = 1. - (noise(q * freq) * 2. - 1.).abs();
            height += amp * edge * edge;
            freq *= 2.11;
            amp *= 0.51;
        }
        let highland = 0.36 + noise(d * 4.49) * 0.79;
        let level = ((j as f32 - 1.) * 0.077).clamp(0., 1.);
        let h = (height * 0.63 + 0.16) * level * (16. + j as f32 * 0.91) * highland;
        let foot = if j == 0 { -3. } else { 0. };
        p + Y * (h + foot - 10.)
    };
    let rows: Vec<Vec<_>> = (0..=ROWS)
        .map(|i| (0..SECTORS).map(|k| local(i, k)).collect())
        .collect();
    let vertex = |j: usize, k: usize| {
        let k = k % SECTORS;
        let v = rows[j][k];
        let a = rows[(j + 1).min(ROWS)][k] - rows[j.saturating_sub(1)][k];
        let b = rows[j][(k + 1) % SECTORS] - rows[j][(k + SECTORS - 1) % SECTORS];
        let n = a.cross(b).unit();
        let tree = V::rgb(0x2d6460).blend(V::rgb(0x567451), noise(v * 0.22));
        let rock = V::rgb(0x546176).blend(V::rgb(0x99a698), noise(v * 0.34));
        let c = tree.blend(
            rock,
            ((v.1 - 0.5) * 0.125 + 1.14 * (0.65 - n.1)).clamp(0., 1.),
        );
        let snow = ((v.1 + noise(v * 0.22) * 7. + 7.2 * n.1 - 21.) * 0.43).clamp(0., 1.);
        (focus + v, n, c.blend(V::rgb(0xfffafa), snow))
    };
    for i in (0..ROWS).step_by(8) {
        for sector in (0..SECTORS).step_by(10) {
            m.patch(1.24, |m, grade| {
                let depth = match grade {
                    Grade::Middle => 1,
                    Grade::Fine => 3,
                    _ => 0,
                };
                for j in i..(i + 8).min(ROWS) {
                    for k in sector..(sector + 10).min(SECTORS) {
                        let a = vertex(j, k);
                        let b = vertex(j + 1, k);
                        let c = vertex(j + 1, k + 1);
                        let d = vertex(j, k + 1);
                        for triangle in [[a, b, c], [a, c, d]] {
                            facet(m, triangle, STONE, depth, 0.86);
                        }
                    }
                }
            });
        }
    }
}

fn pavilion(m: &mut Mesh, base: V, h: f32, tiers: usize) {
    let p = base;
    let walls = 0xa64428;
    for i in 0..tiers {
        m.patch(h * 0.18, |m, grade| {
            let y = p + Y * (2.44 * h * i as f32);
            let width = h * (1.9 - 0.163 * i as f32);
            m.block(
                y + Y * h,
                V(1.46 * width, 2.13 * h, width * 1.46),
                walls,
                WOOD,
            );
            m.block(
                y + Y * h * 0.13,
                V(width * 1.97, 0.23 * h, width * 1.97),
                0xe7c795,
                STONE,
            );
            for k in 0..4 {
                let outward = Z.offset(k as f32 * TAU * 0.25);
                let side = Y.cross(outward);
                for s in -2..=2 {
                    let z = y + side * width * (s as f32 * 0.33) + outward * width * 0.78;
                    m.box_axes(
                        z + Y * h * 1.12,
                        side * width * 0.163,
                        Y * h * 1.18,
                        outward * 0.077,
                        0xf59943,
                        18.,
                    );
                    m.rod(
                        z + side * width * 0.157,
                        z + side * width * 0.157 + Y * h * 2.18,
                        0.071 * h,
                        0x612627,
                        WOOD,
                    );
                }
                let roof = |t: f32, l: f32| {
                    let r = width * (1.47 - 0.87 * l);
                    y + outward * r
                        + side * r * t
                        + Y * ((1.97 + 0.75 * l * l + 0.44 * t.powi(4) * (1. - l)) * h)
                };
                for j in 0..8 {
                    let a = j as f32 * 0.25 - 1.;
                    let b = a + 0.25;
                    for e in 0..3 {
                        let u = e as f32 / 3.;
                        let v = u + 1. / 3.;
                        m.quad(
                            [roof(a, u), roof(b, u), roof(b, v), roof(a, v)],
                            Y,
                            0x164356,
                            STONE,
                        );
                    }
                    if grade == Grade::Base
                        || (grade == Grade::Middle && !matches!(j, 0 | 2 | 4 | 6))
                    {
                        continue;
                    }
                    let ridge = if j == 0 { 0.061 } else { 0.027 };
                    m.rod(roof(a, 0.), roof(a, 0.46), ridge * h, 0x376574, STONE);
                    m.rod(roof(a, 0.46), roof(a, 1.), ridge * h, 0x346571, STONE);
                    m.rod(roof(a, 0.), roof(b, 0.), 0.091 * h, 0x18333d, STONE);
                    m.rod(
                        roof(a, 0.) + Y * h * 0.079,
                        roof(b, 0.) + Y * h * 0.079,
                        0.034 * h,
                        0xaf8547,
                        GOLD,
                    );
                }
            }
        });
    }
    let peak = p + Y * (h * 2.44 * tiers as f32);
    m.taper(
        peak,
        peak + Y * h * 1.93,
        [1.19 * h, 0.04],
        6,
        0x1c5265,
        STONE,
    );
    m.rod(
        peak + Y * h * 1.51,
        peak + Y * h * 3.56,
        0.065 * h,
        0xf8bc49,
        GOLD,
    );
    for i in 0..4 {
        let at = peak + Y * (h * (1.63 + 0.32 * i as f32));
        m.taper(
            at,
            at + Y * h * 0.18,
            [h * (0.39 - 0.069 * i as f32), 0.01],
            7,
            0xaa782f,
            GOLD,
        );
    }
}
fn fall(m: &mut Mesh, p: V, dir: V, r: f32, bottom: f32) {
    let right = Y.cross(dir);
    let drop = p.1 + 0.15 - bottom;
    let vertex = |k: usize, j: usize| {
        let t = j as f32 / 20.;
        let u = k as f32 / 12. - 1.;
        let scallop = 0.07 * (u * 17. + p.0).sin();
        let q = p + Y * 0.16 + right * (u * r * (1. + t * t * 0.27));
        let point = q + dir * (t * 3.41 + 0.02 * t * t + scallop) - Y * (t * t * drop);
        (
            point,
            dir.blend(Y, (1. - t).powi(11)).unit(),
            V(u * r, u.abs(), t),
        )
    };
    for i in 0..24 {
        for j in 0..20 {
            let a = vertex(i, j);
            let b = vertex(i + 1, j);
            let c = vertex(i + 1, j + 1);
            let d = vertex(i, j + 1);
            for (q, n, uv) in [a, b, c, a, c, d] {
                m.vertex(q, n, uv, STREAM);
            }
        }
        let q = vertex(i, 20).0;
        let h = 0.25 + 0.51 * noise(q * 2.3);
        m.stone(q, V(r * 0.31, h, 0.76), 5, 0x98e7da, 17.);
    }
    for k in 0..5 {
        let q = p - Y * (drop - 0.18) + dir * 3.42;
        m.halo(q, X, Z, r * (1.59 + 0.63 * k as f32), 0x81cbd7, 17.);
    }
}
fn crag(m: &mut Mesh, base: V, top: V, r: f32, seed: f32) {
    m.patch(0.38, |m, grade| {
        let sides = 34;
        let point = |i: usize, j: usize| {
            let d = Z.offset((j % sides) as f32 * TAU / sides as f32);
            let t = i as f32 / 9.;
            let rib = noise(d * 3.48 + X * seed);
            let split = noise(d * 11.61 + Z * seed);
            let f = 0.671
                + rib * 0.364
                + split * 0.149
                + 0.36 * (1. - t).powi(2)
                + 0.051 * (8.1 * t + seed + rib * 4.2).sin()
                + 0.067 * noise(d * 6.8 + X * (i as f32 * 0.4));

            let offset = (noise(d * 5.6) - 0.5) * (1.36 - (t - 0.5).abs() * 1.05);
            (base.blend(top, t) + d * (r * f) + Y * offset, d)
        };
        for j in 0..sides {
            for i in 0..9 {
                let (a, n) = point(i, j);
                let (b, _) = point(i, j + 1);
                let (c, _) = point(i + 1, j + 1);
                let (d, _) = point(i + 1, j);
                if i == 8 && j % 2 == 0 {
                    let size = 0.28 + r * noise(c + top) * 0.17;
                    let foot = c.blend(top, 0.117);
                    m.stone(foot, V(size, size * 0.52, size), 5, 0x567b44, TURF);
                }
                let depth = match grade {
                    Grade::Middle => 1,
                    Grade::Fine => 2,
                    _ => 0,
                };
                let tint = V::rgb(0x797b75);
                for [v, w, z] in [[a, b, c], [a, c, d]] {
                    let mut face = (w - v).cross(z - v).unit();
                    if face.dot(n) < 0. {
                        face = -face;
                    }
                    facet(
                        m,
                        [(v, face, tint), (w, face, tint), (z, face, tint)],
                        CLIFF,
                        depth,
                        0.27,
                    );
                }
                if i == 8 {
                    m.tri([c, d, top + Y * 0.19], Y, 0x6c9a41, TURF);
                }
            }
        }
    });
}

fn crossing(m: &mut Mesh, start: V, end: V) {
    let d = (end - start).unit();
    let side = Y.cross(d).unit();
    let at = |t: f32| start.blend(end, t) - Y * (2.6 * t * (1. - t));
    for i in 0..30 {
        let a = at(i as f32 / 30.);
        let b = at((i + 1) as f32 / 30.);
        m.box_axes(
            (a + b) * 0.5,
            side * 1.94,
            Y * 0.19,
            (b - a) * 0.96,
            0x60331d,
            WOOD,
        );
        for sign in [-1., 1.] {
            let offset = side * 0.91 * sign;
            if i % 3 == 0 {
                m.rod(
                    a + offset - Y * 0.23,
                    a + offset + Y * 1.01,
                    0.068,
                    0x5f2323,
                    WOOD,
                );
            }
            m.rod(
                a + offset + Y * 0.92,
                b + offset + Y * 0.92,
                0.052,
                0xd6aa60,
                GOLD,
            );
        }
    }
}

pub fn ranges(m: &mut Mesh, rng: &mut Noise, focus: V) {
    let sea = focus - Y * 9.;
    m.quad(
        [
            sea - X * 225. - Z * 225.,
            sea + X * 225. - Z * 225.,
            sea + X * 225. + Z * 225.,
            sea - X * 225. + Z * 225.,
        ],
        Y,
        0x28788a,
        WATER,
    );
    mountains(m, focus);
    for (i, (x, z, h, r)) in [
        (-34., -30., 6., 5.3),
        (-18., -50., 2.6, 6.),
        (9., -43., 2.1, 4.6),
        (24., -32., 5.2, 5.6),
        (50., -22., 11.4, 6.),
        (45., -5., 2., 4.),
        (37., 16., 4., 5.),
        (31., 32., 4.6, 5.4),
        (17., 41., 3.6, 6.),
        (-6., 46., 1.8, 6.),
        (-31., 36., 9.5, 7.),
        (-38., 19., 2., 3.9),
        (-40., 4., -1., 5.),
        (-46., -6., 1.1, 4.),
        (-58., -19., 5.5, 6.),
    ]
    .into_iter()
    .enumerate()
    {
        let p = focus + V(x, h, z);
        let dir = V(-x, 0., -z).unit();
        let right = Y.cross(dir);
        let base = V(p.0, sea.1 - 2., p.2);
        crag(m, base, p, r, i as f32);
        for j in 0..3 {
            let d = dir.offset(2.64 + j as f32 * 1.71);
            let q = p + d * (r * 0.86) - Y * rng.between(1.9, 6.9);
            crag(
                m,
                base + d * r,
                q,
                r * rng.between(0.23, 0.59),
                rng.next() * 27.,
            );
            grove::pine(m, q, rng.between(1.6, 3.2));
        }
        for j in 0..13 {
            let theta = TAU * (j as f32 + 0.45) / 13.;
            let d = dir.offset(theta);
            let width = r * rng.between(0.083, 0.201);
            let ledge = p + d * (r * rng.between(0.78, 1.04)) - Y * rng.between(0.5, 4.23);
            let foot = base + d * (r * 1.03);
            let middle = foot.blend(ledge, rng.between(0.41, 0.71)) + d * r * 0.047;
            let tint = rng.choice(&[0x666c6a, 0x6b777c, 0x777767, 0x8a8887]);
            if d.dot(dir) < 0.96 {
                m.taper(foot, middle, [width * 1.32, width], 5, tint, CLIFF);
                m.taper(middle, ledge, [width, width * 0.74], 5, tint, CLIFF);
                m.stone(
                    ledge,
                    V(width * 0.81, width * 0.38, width * 0.82),
                    6,
                    0x50703a,
                    TURF,
                );
                if j % 3 == 1 {
                    grove::pine(m, ledge + Y * width * 0.11, rng.between(1.31, 2.6));
                }
            }
        }
        for _ in 0..12 {
            let offset = right * rng.between(-0.78, 0.78) + dir * rng.between(-0.56, 0.52);
            if (0.44..=0.76).contains(&offset.length()) {
                grove::pine(m, p + offset * r, rng.between(1.34, 3.51));
            }
        }
        if i % 3 == 0 || i == 1 {
            pavilion(
                m,
                p,
                if i == 1 { 0.984 } else { 0.648 },
                if i == 1 || i == 10 { 4 } else { 2 },
            );
        }
        if i % 3 != 2 {
            fall(m, p + dir * r * 0.897, dir, r * 0.174, sea.1);
        }
    }
    for (a, b) in [
        (V(-18., 2.8, -50.), V(9., 2.3, -43.)),
        (V(37., 4.2, 16.), V(31., 4.8, 32.)),
        (V(-40., -0.8, 4.), V(-46., 1.3, -6.)),
    ] {
        crossing(m, focus + a, focus + b);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[test]
    fn refining_a_face_preserves_the_exact_three_boundary_edges() {
        let p = |v| (v, Y, V::rgb(0x818896));
        let triangle = [p(V(-0.37, 1.7, 4.)), p(X * 3.1), p(Z * 3.87 + Y * 0.7)];
        let contour = |level| {
            let mut m = Mesh::default();
            facet(&mut m, triangle, STONE, level, 0.46);
            let mut edges = BTreeMap::new();
            for vertices in m.data.as_chunks::<120>().0 {
                let at =
                    |offset: usize| <[u8; 12]>::try_from(&vertices[offset..offset + 12]).unwrap();
                let (x, y, z) = (at(0), at(40), at(80));
                for (a, b) in [(x, y), (y, z), (z, x)] {
                    *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
            edges.retain(|_, count| *count == 1);
            edges
        };
        let outline = contour(0);
        assert_eq!(outline.len(), 3);
        for depth in 1..=3 {
            assert_eq!(contour(depth), outline);
        }
    }
}
