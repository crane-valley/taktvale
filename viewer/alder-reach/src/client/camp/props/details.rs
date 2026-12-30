use super::*;

// Lobed fruit with a darker base and a highlight along the upper shoulders.
pub(super) fn apple(m: &mut Mesh, p: V, col: u32, size: f32) {
    let point = |i: u32, j: u32| {
        let angle = TAU * (i % 10) as f32 / 10.;
        let u = Z.offset(angle);
        let t = j as f32 / 6.;
        let (s, c) = (std::f32::consts::PI * t).sin_cos();
        let y = -c * 0.89 + 0.056 * (10. * t).sin();
        let radial = s * (1. - c * 0.086 + 0.048 * (angle * 5.).sin());
        let n = (Y * (-c) + u * s).unit();
        let tint = V::rgb(col).blend(V::rgb(0xffc557), 0.28 * t * t) * (0.63 + 0.46 * t);
        (p + Y * (y * size) + u * (radial * size), n, tint)
    };
    for i in 0..10 {
        for j in 0..6 {
            let a = point(i, j);
            let b = point(i + 1, j);
            let c = point(i + 1, j + 1);
            let d = point(i, j + 1);
            for (at, n, col) in [a, b, c, a, c, d] {
                m.vertex(at, n, col, 19.);
            }
        }
    }
    let tip = p + Y * size * 0.86;
    m.rod(
        tip,
        tip + Y * size * 0.39 + X * size * 0.12,
        size * 0.065,
        0x663724,
        WOOD,
    );
    grove::spray(
        m,
        tip + Y * size * 0.21,
        (X + Z * 0.29 + Y * 0.14) * size * 0.77,
        Z * size * 0.26,
        V::rgb(0x3d8527),
        V::rgb(0xf3d65a),
        11.,
    );
}

fn ivy(m: &mut Mesh, p: V, dir: V, seed: u32) {
    let mut r = Noise::seed(seed + 261);
    let mut a = p;
    for _ in 0..r.between(5., 13.) as usize {
        let b = a - Y * 0.048 + dir * r.between(-0.031, 0.043);
        m.rod(a, b, 0.007, 0x513421, WOOD);
        for s in [-1., 1.] {
            let leaf = (dir * s - Y * r.between(0.11, 1.25) + Z * 0.26) * r.between(0.059, 0.125);
            grove::spray(
                m,
                b,
                leaf,
                leaf.cross(Z) * 0.392,
                V::rgb(0x2b5933),
                V::rgb(r.choice(&[0xb5be36, 0x86c632, 0xedbb38])),
                11.,
            );
        }
        a = b;
    }
}

pub(super) fn cottage(m: &mut Mesh, p: V, variant: u32) {
    let bronze = 0xc98131;
    let dark = 0x532b22;
    let sill = p + Z * 0.563;
    let eye = sill + Y * 1.171;
    m.taper(
        eye - Z * 0.103,
        eye + Z * 0.057,
        [0.155, 0.155],
        12,
        dark,
        WOOD,
    );
    m.taper(
        eye + Z * 0.057,
        eye + Z * 0.069,
        [0.135, 0.132],
        12,
        bronze,
        GOLD,
    );
    m.taper(
        eye + Z * 0.07,
        eye + Z * 0.08,
        [0.109, 0.107],
        12,
        0xffb554,
        18.,
    );
    for d in [X, Y] {
        m.rod(
            eye + Z * 0.082 - d * 0.115,
            eye + Z * 0.082 + d * 0.115,
            0.014,
            dark,
            WOOD,
        );
    }
    for side in [-1., 1.] {
        let from = sill + Y * 0.91 + X * 0.59 * side;
        let to = sill + Y * 1.51;
        m.rod(from, to, 0.033, bronze, GOLD);
        m.block(
            sill + X * side * 0.233 + Y * 0.534,
            V(0.045, 0.656, 0.076),
            0x663527,
            WOOD,
        );
        let rail = sill + Y * (0.53 + side * 0.237) + Z * 0.034;
        m.block(rail, V(0.399, 0.051, 0.023), dark, WOOD);
        for dir in [-1., 1.] {
            m.stone(
                rail + Z * 0.017 + X * (dir * 0.151),
                V(0.018, 0.019, 0.012),
                5,
                bronze,
                GOLD,
            );
        }
        for k in 0..5 {
            let s = p + X * side * 0.632 + Z * (k as f32 * 0.2 - 0.41);
            m.block(s + Y * 0.162, V(0.059, 0.098, 0.18), 0x827474, STONE);
            let root = s + Y * 0.39 + X * side * 0.07;
            m.rod(root, root + Y * 0.143, 0.008, 0x45802f, WOOD);
            let top = root + Y * 0.14;
            for j in 0..6 {
                let r = (j as f32 * TAU / 6.).sin_cos();
                let petal = Z * r.0 + Y * r.1;
                grove::spray(
                    m,
                    top,
                    petal * 0.071 + X * side * 0.017,
                    petal.cross(X) * 0.026,
                    V::rgb(0xffac4c),
                    V::rgb(if k % 2 == 0 { 0xffdd62 } else { 0xfa6965 }),
                    15.,
                );
            }
            m.stone(
                top + X * side * 0.019,
                V(0.02, 0.021, 0.02),
                4,
                0x772a15,
                WOOD,
            );
        }
        for z in [-0.54, 0., 0.54] {
            let beam = p + X * side * 0.61 + Z * z + Y * 0.79;
            m.rod(
                beam - Y * 0.143,
                beam + X * side * 0.129 + Y * 0.029,
                0.035,
                dark,
                WOOD,
            );
        }
        let corner = p + Z * 0.669 + Y * 0.862 + X * side * 0.628;
        ivy(m, corner, X, variant + u32::from(side > 0.));
        for n in 0..3 {
            let at = p + Z * 0.738 + Y * 0.802 + X * (side * 0.71) + Z * (n as f32 * -0.664);
            m.stone(at, V(0.049, 0.066, 0.054), 5, bronze, GOLD);
        }
    }
    let door = sill + Z * 0.086;
    m.block(door + Y * 0.139, V(0.608, 0.107, 0.23), 0x805039, WOOD);
    m.block(
        door + Y * 0.07 + Z * 0.13,
        V(0.716, 0.093, 0.24),
        0x997153,
        WOOD,
    );
    let lamp = sill + X * (-0.371) + Z * 0.074 + Y * 0.76;
    for y in [-0.109, -0.081, 0.081, 0.113] {
        let level = lamp + Y * y;
        let radius = if y.abs() > 0.1 { 0.067 } else { 0.092 };
        m.taper(level, level + Y * 0.013, [radius, radius], 8, dark, WOOD);
    }
    m.rod(lamp - Y * 0.127, lamp - Y * 0.188, 0.014, bronze, GOLD);
    let banner = sill + X * 0.36 + Y * 0.902;
    let tint = [0xc54128, 0x1b7659, 0x24689d, 0x9f3b50][(variant % 4) as usize];
    m.block(banner - Y * 0.161, V(0.16, 0.303, 0.029), tint, CLOTH);
    m.tri(
        [
            banner - Y * 0.306 - X * 0.08,
            banner - Y * 0.306 + X * 0.08,
            banner - Y * 0.415,
        ],
        Z,
        tint,
        CLOTH,
    );
    let star = banner - Y * 0.161 + Z * 0.019;
    m.quad(
        [
            star + Y * 0.093,
            star + X * 0.052,
            star - Y * 0.093,
            star - X * 0.052,
        ],
        Z,
        0xffc657,
        GOLD,
    );
    let pot = p + X * 0.407 + Z * 0.712;
    m.taper(pot, pot + Y * 0.15, [0.094, 0.136], 9, 0xb04124, WOOD);
    m.taper(
        pot + Y * 0.128,
        pot + Y * 0.16,
        [0.152, 0.153],
        9,
        0xf2a942,
        WOOD,
    );
    let mut r = Noise::seed(7543 + variant);
    for _ in 0..8 {
        let q = pot + Y * 0.163 + X * r.between(-0.07, 0.07) + Z * r.between(-0.048, 0.051);
        grove::wildflower(m, q, &mut r, 0.53);
    }
    let chimney = p + X * 0.37 - Z * 0.289;
    for k in 0..4 {
        let q = chimney + Y * (1.28 + 0.069 * k as f32);
        m.block(q, V(0.213, 0.011, 0.231), 0xe3aa66, STONE);
    }
    m.block(chimney + Y * 1.671, V(0.196, 0.044, 0.208), 0x332730, STONE);
}

pub(super) fn coffer(m: &mut Mesh, p: V) {
    let bronze = 0xb97a33;
    for s in [-1., 1.] {
        let front = p + Z * s * 0.304;
        for x in [-1., 1.] {
            let plate = front + X * x * 0.245;
            for y in [0.089, 0.261, 0.429] {
                m.stone(plate + Y * y, V(0.019, 0.02, 0.018), 5, 0xfac068, GOLD);
            }
            let corner = p + X * x * 0.351 + Z * s * 0.281;
            for y in [0.063, 0.419] {
                m.block(corner + Y * y, V(0.086, 0.057, 0.068), bronze, GOLD);
            }
        }
        let lock = front + Z * s * 0.034 + Y * 0.288;
        m.block(lock, V(0.022, 0.046, 0.011), 0x292631, STONE);
        let q = p + X * s * 0.4 + Y * 0.264;
        m.block(q, V(0.034, 0.111, 0.159), bronze, GOLD);
        m.rod(q - Z * 0.086, q + Z * 0.086, 0.029, 0xffc76c, GOLD);
        let band = p + X * s * 0.248 + Y * 0.514;
        m.block(band, V(0.077, 0.016, 0.611), 0x354151, GOLD);
    }
}

fn garland(m: &mut Mesh, a: V, b: V) {
    let d = b - a;
    let width = d.length();
    let tangent = d.unit();
    let out = tangent.cross(Y).unit();
    let sag = (width * 0.082).min(0.329);
    let line = |t: f32| a + d * t - Y * (4. * sag * t * (1. - t));
    let count = (width * 4.4) as i32;
    for k in 0..count {
        m.rod(
            line(k as f32 / count as f32),
            line((k + 1) as f32 / count as f32),
            0.009,
            0x4e3025,
            WOOD,
        );
        if k == 0 {
            continue;
        }
        let q = line((k as f32 + 0.06) / count as f32);
        if k % 4 == 0 {
            let p = q - Y * 0.125;
            m.rod(q, p, 0.008, 0x533136, WOOD);
            m.stone(p, V(0.055, 0.073, 0.057), 6, 0xffbd55, 18.);
            m.taper(
                p - Y * 0.063,
                p - Y * 0.076,
                [0.044, 0.031],
                6,
                0x643024,
                GOLD,
            );
            m.taper(
                p + Y * 0.06,
                p + Y * 0.082,
                [0.052, 0.033],
                6,
                0x773625,
                GOLD,
            );
            m.rod(p - Y * 0.068, p - Y * 0.145, 0.009, 0xb02916, CLOTH);
        } else {
            let tip = q - Y * (0.113 + 0.036 * (k % 2) as f32) + out * 0.054;
            let c = [0xea5836, 0xe9ac36, 0x59af9a, 0x30619b, 0xf7e4b1][k as usize % 5];
            m.tri(
                [q - tangent * 0.074, q + tangent * 0.074, tip],
                out,
                c,
                CLOTH,
            );
            m.tri(
                [
                    q - tangent * 0.03 + out * 0.018,
                    q + tangent * 0.03 + out * 0.018,
                    tip.blend(q, 0.31) + out * 0.027,
                ],
                out,
                0xffde80,
                GOLD,
            );
        }
    }
}

pub(super) fn bunting(m: &mut Mesh, buildings: &[Building]) {
    let mut cabins = buildings
        .iter()
        .filter(|b| b.kind == Structure::Cabin)
        .collect::<Vec<_>>();
    cabins.sort_by_key(|b| (b.at[0], b.at[1], b.id));
    for pair in cabins.windows(2) {
        let a = alder::position(pair[0].at);
        let b = alder::position(pair[1].at);
        let offset = Y * 1.69 + Z * 0.722;
        if (2.3..=6.1).contains(&(a - b).length()) {
            for p in [a, b] {
                m.rod(p + offset - Y * 0.18, p + offset, 0.015, 0xb9712b, GOLD);
            }
            garland(m, a + offset, b + offset);
        }
    }
}

pub(super) fn hatchet(m: &mut Mesh, grip: V, end: V, side: V) {
    let forward = (end - grip).unit();
    let down = side.cross(forward).unit();
    let base = grip - forward * 0.136;
    m.taper(base, end, [0.018, 0.023], 8, 0x9f572a, WOOD);
    m.taper(
        base,
        base + forward * 0.027,
        [0.025, 0.02],
        8,
        0xe8a441,
        GOLD,
    );
    m.taper(
        end - forward * 0.116,
        end - forward * 0.027,
        [0.031, 0.028],
        9,
        0x504151,
        STONE,
    );
    for i in 0..3 {
        let p = end - forward * (0.064 + i as f32 * 0.025);
        m.taper(p, p + forward * 0.009, [0.032, 0.032], 9, 0xffc066, GOLD);
    }
    let pivot = end - forward * 0.023;
    for sign in [-1., 1.] {
        let n = side * sign;
        let a = pivot - forward * 0.054 + n * 0.032;
        let b = pivot + forward * 0.053 + n * 0.032;
        let c = pivot + forward * 0.069 + down * 0.084 + n * 0.019;
        let d = pivot - forward * 0.093 + down * 0.106 + n * 0.019;
        let l = pivot - forward * 0.105 + down * 0.126;
        let r = pivot + forward * 0.076 + down * 0.108;
        m.quad([a, b, c, d], n, 0x495776, 21.);
        m.quad([d, c, r, l], n, 0xd0edff, 21.);
        m.quad(
            [a, a - n * 0.032, d - n * 0.019, d],
            -forward,
            0x37425a,
            STONE,
        );
        m.quad(
            [b, b - n * 0.032, c - n * 0.019, c],
            forward,
            0x37425a,
            STONE,
        );
        m.quad([a, b, b - n * 0.032, a - n * 0.032], -down, 0x303b55, STONE);
        m.stone(pivot + n * 0.032, V(0.018, 0.019, 0.019), 6, 0xffbb66, GOLD);
    }
}
