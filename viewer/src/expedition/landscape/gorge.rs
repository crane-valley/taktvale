use super::*;

fn shelf(m: &mut Mesh, p: V, d: V, r: f32, bottom: f32, colour: u32) {
    let side = Y.cross(d);
    let at = |i: usize, j: usize| {
        let (s, c) = (TAU * (i % 11) as f32 / 11.).sin_cos();
        let radial = d * (0.67 * c) + side * s;
        let rough = noise(radial * 3.21 + p * 0.73);
        let n = 0.79 + 0.34 * rough;
        let lip = p + radial * (r * n) + Y * r * (rough - 0.5) * 0.22;
        match j {
            0 => V(lip.0, bottom - 0.6, lip.2) - d * r * 0.27 + radial * (n * r * 0.32),
            1 => lip - Y * (r * (0.31 + 0.43 * rough)) + radial * r * 0.15,
            2 => lip - radial * r * 0.056 - Y * r * 0.14,
            _ => lip,
        }
    };
    for i in 0..11 {
        let n = (at(i, 3) - p).unit();
        for j in 0..3 {
            let mat = if j == 2 { TURF } else { CLIFF };
            let c = if j == 2 { 0x718947 } else { colour };
            let a = at(i, j);
            let b = at(i + 1, j);
            let v = at(i, j + 1);
            let w = at(i + 1, j + 1);
            m.tri([a, b, v], n, c, mat);
            m.tri([b, w, v], n, c, mat);
        }
        m.tri(
            [at(i, 3), p + Y * r * 0.085, at(i + 1, 3)],
            Y,
            0x628641,
            TURF,
        );
    }
}

fn spillway(m: &mut Mesh, start: V, end: V, side: V, width: f32) {
    let forward = (end - start).unit();
    for i in 0..8 {
        let edge = |j: usize, s: f32| {
            let t = j as f32 / 8.;
            let margin = 1.51 + (1. - t) * 0.18 * (t * 7.1 + s * 1.38).sin();
            let p = start.blend(end, t) + side * s * margin * width;
            if j == 8 { p + forward * 0.28 } else { p }
        };
        let a = edge(i, -1.);
        let b = edge(i, 1.);
        let c = edge(i + 1, 1.);
        let d = edge(i + 1, -1.);
        m.quad([a, b, c, d], Y, 0x228c99, WATER);
        for (p, q, n) in [(a, d, -side), (b, c, side)] {
            m.quad([p, q, q - Y * 0.98, p - Y * 0.98], n, 0x607268, CLIFF);
            let r = width * (0.155 + noise(p * 2.) * 0.24);
            m.stone(
                p + n * r * 0.27 - Y * 0.063,
                V(r, 0.058 + r * 0.72, r),
                6,
                0x547745,
                TURF,
            );
        }
    }
}
fn cascade(m: &mut Mesh, lip: V, dir: V, r: f32, bottom: f32, seed: f32) {
    let side = Y.cross(dir);
    let drop = lip.1 - bottom;
    let travel = drop.sqrt() * (0.81 + 0.095 * seed.sin());
    let impact = lip - Y * drop + dir * travel;
    for k in 0..3 {
        let (shift, width, throw) = match k {
            0 => (0., r, 0.),
            1 => (-r * 1.23, r * 0.162, 0.21),
            _ => (r * 1.19, r * 0.24, -0.26),
        };
        m.patch(width.min(0.17), |m, grade| {
            let cols = if k == 0 {
                match grade {
                    Grade::Base => 12,
                    Grade::Middle => 19,
                    Grade::Fine => 40,
                    _ => 26,
                }
            } else {
                6
            };
            let rows = match grade {
                Grade::Base => 10,
                Grade::Fine => 30,
                _ => 18,
            };
            let point = |x: i32, y: i32| {
                let u = (x as f32 * 2. / cols as f32) - 1.;
                let t = y as f32 / rows as f32;
                let wave = (u * 16. + seed * 1.9).sin() * 0.087 + (u * 6.8 - seed).sin() * 0.064;
                let drift = t * t * (u * 0.22 + 0.13 * (u * 3.51 + seed).sin());
                let q = lip + side * (shift + width * (u + drift));
                let stretch = 0.24 * (t * 0.42 - (t * 1.12).sin());
                let pos = q + dir
                    * (t * (travel + throw) + wave + stretch + 0.083 * (t * 11. + seed).sin())
                    - Y * (drop * t * t);
                let normal = (dir * (drop * t * 2.) + Y * travel + side * wave).unit();
                (pos, normal, V(u * width + shift, u.abs(), t))
            };
            for x in 0..cols {
                for y in 0..rows {
                    let a = point(x, y);
                    let b = point(x + 1, y);
                    let c = point(x + 1, y + 1);
                    let d = point(x, y + 1);
                    for (q, n, uv) in [a, b, c, a, c, d] {
                        m.vertex(q, n, uv, STREAM);
                    }
                }
            }
        });
    }
    let mut foam = Noise::seed(seed.to_bits() ^ 0x61f3021);
    for i in 0..37 {
        let q = impact + side * foam.between(-1.39, 1.39) * r + dir * foam.between(-0.52, 0.93);
        let size = foam.between(0.19, 0.61);
        let h = foam.between(0.08, 0.69);
        m.stone(q, V(size, h, size * 1.3), 5, 0x98e7da, 17.);
        if i < 17 {
            let spray = q + Y * foam.between(0.35, 1.28) + dir * foam.between(0.17, 0.89);
            m.stone(spray, V(0.061, 0.09, 0.086), 4, 0xd4fff5, 17.);
        }
    }
    for band in 0..4 {
        let edge = |i: i32| {
            let d = Z.offset(TAU * (i % 49) as f32 / 49.);
            let k = (band as f32 + 0.93) * 0.414 + noise(d * 4.17 + lip) * 0.45;
            let sz = 1.05 + r * 0.74;
            let mid = impact + dir * (0.27 + 0.22 * k) + Y * (0.027 + 0.016 * band as f32);
            mid + side * sz * k * d.0 + dir * k * 1.33 * d.2
        };
        for i in 0..49 {
            if foam.next() > 0.94 - band as f32 * 0.149 {
                continue;
            }
            let a = edge(i);
            let b = edge(i + 1);
            let w = foam.between(0.018, 0.133) / (1. + band as f32);
            m.quad(
                [a, b, b.blend(impact, w * 0.51), a.blend(impact, w)],
                Y,
                0xdcfff1,
                17.,
            );
        }
    }
}
fn willow(m: &mut Mesh, p: V, r: f32, seed: u32) {
    let mut rng = Noise::seed(seed);
    for i in 0..8 {
        let dir = X.offset(TAU * i as f32 / 8. + rng.next() * 0.61);
        let mut root = p + dir * r * 0.51;
        let size = rng.between(0.19, 0.48) * r;
        let tint = rng.choice(&[0x8d9a41, 0x6e8939, 0x467649, 0x7a983e]);
        m.stone(root, V(size, size * 0.73, size), 5, tint, TURF);
        root = root + dir * size * 0.77;
        for _ in 0..7 {
            let tip = root + dir * rng.between(-0.18, 0.24) * size - Y * size * 0.58;
            let w = dir.cross(Y) * size * 0.32;
            m.tri([root - w, root + w, tip - Y * size * 0.48], dir, tint, 11.);
            root = tip;
        }
    }
}

pub fn bank(m: &mut Mesh, p: V, dir: V, r: f32, index: usize, bottom: f32) {
    let side = Y.cross(dir);
    let mut rng = Noise::seed(0x1089547 ^ (index as u32 * 199));
    let incline = rng.between(-0.43, 0.72);
    let water = matches!(index, 0 | 1 | 3 | 5 | 8 | 10 | 12 | 13);
    for slot in 0..11 {
        let angle = (slot as f32 / 11. - 0.5) * TAU;
        if water && angle.abs() < 0.73 {
            continue;
        }
        let d = dir.offset(angle + incline * 0.31);
        let size = rng.between(0.145, 0.441) * r;
        let depth = rng.between(0.066, 0.76);
        let height = (p.1 - bottom) * depth;
        let foot = p + d * (r * (1.07 + depth * 0.51)) - Y * height;
        let colour = rng.choice(&[0x5b656a, 0x8a8072, 0x69726e, 0x425969]);
        shelf(m, foot, d, size, bottom, colour);
        let seed = rng.next().to_bits();
        if slot % 2 == 0 {
            willow(m, foot + d * size * 0.43, size * 0.51, seed);
        }
        if slot % 3 == 0 {
            grove::pine(m, foot + Y * (size * 0.03), rng.between(1.31, 3.41));
        }
    }
    if matches!(index, 0 | 1 | 3 | 6 | 9 | 10 | 13) {
        let (h, n) = match index {
            1 => (1.14, 5),
            3 => (0.88, 3),
            10 => (1.15, 3),
            0 => (0.63, 1),
            _ => (0.74, 2),
        };
        pavilion(m, p - dir * (r * 0.075), h, n);
        if r > 7. {
            for s in [-1., 1.] {
                let foot = p + side * (r * s * 0.57);
                pavilion(m, foot, 0.51, 1);
            }
        }
    }
    if water {
        let width = r * rng.between(0.138, 0.295);
        let lip = p + dir * r * 1.238 + Y * 0.41;
        let elevation = lip.1 - bottom;
        let seed = index as f32 * 7.82;
        shelf(
            m,
            lip - Y * (0.31 + 0.18 * width) - dir * width * 0.75,
            dir,
            width * 1.65,
            bottom,
            0x506271,
        );
        spillway(m, p + dir * (r * 0.38) + Y * 0.39, lip, side, width);
        if matches!(index, 3 | 8 | 10) {
            let drop = elevation * 0.51;
            let impact = lip - Y * drop + dir * (drop.sqrt() * (0.81 + 0.095 * seed.sin()));
            let midway = impact + dir * width * 0.55;
            shelf(
                m,
                midway - Y * width * 0.32,
                dir,
                width * 2.55,
                bottom,
                0x615e57,
            );
            let lower = midway + dir * width * 1.69 + side * width * 0.35;
            spillway(m, impact - dir * width * 0.93, lower, side, width * 1.16);
            cascade(m, lip, dir, width * 0.82, impact.1, seed);
            cascade(m, lower, dir.offset(0.33), width * 1.18, bottom, seed + 1.1);
        } else {
            cascade(m, lip, dir, width, bottom, seed);
        }
        for s in [-1., 1.] {
            let bank = lip + side * s * width * 1.63 - Y * 0.32;
            willow(m, bank, width * 0.42, rng.next().to_bits());
            m.stone(
                bank,
                V(width * 0.55, 0.47, width * 0.82),
                7,
                0x5f645c,
                CLIFF,
            );
        }
    }
}
