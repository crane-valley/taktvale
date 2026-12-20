use crate::{math::*, mesh::*, world};
use std::f32::consts::TAU;

fn lantern(m: &mut Mesh, p: V) {
    m.taper(p, p + Y * 0.28, [0.55, 0.43], 8, 0x536372, STONE);
    m.rod(p + Y * 0.28, p + Y * 2.92, 0.117, 0x772d2c, WOOD);
    for y in [0.56, 2.46, 2.88] {
        m.rod(p + Y * y, p + Y * (y + 0.09), 0.16, 0xefaf5b, GOLD);
    }
    let b = p + Y * 2.97;
    m.taper(b, b + Y * 0.1, [0.24, 0.42], 8, 0x202c40, STONE);
    m.stone(b + Y * 0.46, V(0.34, 0.46, 0.34), 8, 0xffad50, GLOW);
    for k in 0..6 {
        let right = X.offset(TAU * k as f32 / 6.);
        m.rod(
            b + right * 0.33,
            b + Y * 0.85 + right * 0.33,
            0.025,
            0x743e34,
            WOOD,
        );
    }
    m.taper(b + Y * 0.8, b + Y * 1.15, [0.62, 0.09], 6, 0x205462, STONE);
    m.stone(b + Y * 1.2, V(0.11, 0.19, 0.11), 6, 0xffc870, GOLD);
}

fn arch(m: &mut Mesh, p: V, right: V, front: V) {
    let wood = 0x9b3929;
    for s in [-1., 1.] {
        let q = p + right * s * 3.3;
        m.taper(q - Y * 0.5, q + Y * 0.8, [0.8, 0.62], 8, 0x45465c, STONE);
        m.taper(q + Y * 0.7, q + Y * 6.2, [0.444, 0.31], 12, wood, WOOD);
        for y in [1., 4.5, 5.62] {
            m.rod(q + Y * y, q + Y * (y + 0.14), 0.46, 0xd49545, GOLD);
        }
        let flag = q + front * 0.51 + Y * 4.5;
        let bot = flag - Y * 2.43;
        m.quad(
            [
                flag - right * 0.49,
                flag + right * 0.49,
                bot + right * 0.49,
                bot - right * 0.49,
            ],
            front,
            0x184455,
            CLOTH,
        );
        m.tri(
            [bot - right * 0.49, bot + right * 0.49, bot - Y * 0.48],
            front,
            0xe7a447,
            GOLD,
        );
        m.halo(
            flag + front * 0.03 - Y * 1.38,
            Y,
            right,
            0.32,
            0xffd284,
            GLOW,
        );
    }
    for y in [4.9, 6.] {
        m.box_axes(p + Y * y, right * 10.6, Y * 0.31, front * 0.45, wood, WOOD);
    }
    for side in [-1., 1.] {
        for i in 0..12 {
            let a = i as f32 / 12.;
            let b = (i + 1) as f32 / 12.;
            let end = |t: f32| p + right * (side * t * 6.3) + Y * (6.2 + 0.75 * t * t * t);
            m.rod(end(a), end(b), 0.32, 0x1b4252, STONE);
            m.rod(
                end(a) + front * 0.32,
                end(b) + front * 0.32,
                0.061,
                0xecac4a,
                GOLD,
            );
        }
    }
    let crest = p + Y * 5.6 + front * 0.58;
    m.rod(crest - front * 0.17, crest, 0.73, 0x243442, STONE);
    m.halo(crest + front * 0.017, Y, right, 0.63, 0xffc577, GLOW);
    m.taper(
        crest + front * 0.05 - Y * 0.45,
        crest + front * 0.05,
        [0., 0.22],
        4,
        0x87efdd,
        GLOW,
    );
    m.taper(
        crest + front * 0.05,
        crest + front * 0.05 + Y * 0.45,
        [0.22, 0.],
        4,
        0x87efdd,
        GLOW,
    );
}

pub fn make() -> Mesh {
    let mut m = Mesh::default();
    let mut rng = Noise::seed(713);
    m.sky();
    world::ranges(&mut m, &mut rng, V::default());
    let zero = V::default();
    m.block(-Y * 2.08, V(37., 4., 37.), 0x596963, STONE);
    m.block(-Y * 0.124, V(36.7, 0.218, 36.7), 0xa0ba72, TURF);
    m.rod(-Y * 0.16, zero, 14.66, 0xcbb28b, PATH);
    m.rod(Y * 0.001, Y * 0.002, 4.55, 0x86948e, PATH);
    for r in [2.68, 2.87, 4.5, 7.86, 8., 13.82, 14., 14.35] {
        m.halo(Y * 0.012, X, Z, r, 0x9c613f, GOLD)
    }
    for k in 0..48 {
        let x = k as f32 * TAU / 48.;
        let d = Z.offset(x);
        let r = X.offset(x);
        let p = d * 14.19 + Y * 0.014;
        m.tri(
            [p - r * 0.13, p + r * 0.13, p - d * 0.52],
            Y,
            0xc18342,
            GOLD,
        );
        if k % 6 == 0 {
            let q = d * 6. + Y * 0.01;
            m.quad(
                [q + d * 1.65, q - r * 0.34, q - d * 1.35, q + r * 0.34],
                Y,
                0x98644b,
                WOOD,
            );
            m.quad(
                [
                    q + d * 1.28 + Y * 0.006,
                    q - r * 0.235 + Y * 0.006,
                    q - d * 1.14 + Y * 0.006,
                    q + r * 0.235 + Y * 0.006,
                ],
                Y,
                0xe8d39f,
                STONE,
            );
            m.tri(
                [
                    d * 1.15 + Y * 0.014,
                    d * 2.8 - r * 0.42 + Y * 0.014,
                    d * 2.8 + r * 0.42 + Y * 0.014,
                ],
                Y,
                0xce934d,
                GOLD,
            );
        }
    }
    for i in 0..4 {
        let a = i as f32 * TAU * 0.25;
        let d = Z.offset(a);
        let r = X.offset(a);
        let centre = d * 15.4;
        arch(&mut m, centre + d * 1.47, r, -d);
        for j in -4..4 {
            let p = centre + r * (j as f32 * 3.85 + 1.925);
            m.box_axes(p - Y * 0.04, r * 3.84, Y * 0.63, d * 0.8, 0x47606a, STONE);
            m.box_axes(p + Y * 0.246, r * 3.84, Y * 0.104, d * 0.84, 0xebc775, GOLD);
            if j % 2 == 0 {
                lantern(&mut m, centre + r * (j as f32 * 3.85));
            }
        }
        for _ in 0..28 {
            let p = d * rng.between(17.7, 23.) + r * rng.between(-17., 17.);
            if p.dot(r).abs() < 4.6 {
                continue;
            }
            let h = rng.between(3., 10.);
            m.stone(p - Y * 1.5, V(2.3, 2., 2.3), 8, 0x44596b, STONE);
            if rng.next() < 0.48 {
                world::pine(&mut m, p, h)
            } else {
                world::maple(&mut m, p, &mut rng, h * 0.85)
            }
        }
        for _ in 0..340 {
            let x = rng.between(-15., 15.);
            let p = d * rng.between(10.1, 15.) + r * x;
            if p.length() < 14.68 {
                continue;
            }
            let colour = rng.choice(&[0xb3c368, 0x89954f, 0x45693d, 0xe9c057]);
            let tip = p + Y * rng.between(0.06, 0.35) + X * 0.06;
            m.tri([p - X * 0.04, p + X * 0.04, tip], Y, colour, PLANT);
        }
    }
    m
}
