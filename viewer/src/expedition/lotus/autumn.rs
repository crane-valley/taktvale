use super::*;

fn blade(m: &mut Mesh, centre: V, along: V, side: V, tint: V, ridges: bool) {
    let n = (side.cross(along).unit() + Y * 0.61).unit();
    for sign in [-1., 1.] {
        let mut last = along;
        if ridges {
            for &(x, y) in &[
                (0.176, 0.36),
                (0.49, 0.671),
                (0.38, 0.19),
                (0.69, 0.27),
                (0.33, -0.11),
                (0.11, -0.153),
            ] {
                let d = side * (x * sign) + along * y + n * ((1. - y) * 0.11 * along.length());
                let face = (n + side.unit() * (0.27 * sign)).unit();
                m.vertex(centre, face, tint * 0.71, 11.);
                m.vertex(centre + last, face, tint * 1.09, 11.);
                m.vertex(centre + d, face, tint * 1.15, 11.);
                last = d;
            }
        } else {
            let d = side * sign * 0.61 + along * 0.21;
            m.vertex(centre - along * 0.22, n, tint * 0.81, 11.);
            m.vertex(centre + last, n, tint * 1.21, 11.);
            m.vertex(centre + d, n, tint, 11.);
        }
    }
}

pub(super) fn fall(m: &mut Mesh, p: V, t: f32, c: u32, s: f32) {
    let side = Z.offset(t);
    let d = side.cross(Y) * t.cos() + Y * t.sin();
    blade(
        m,
        p,
        d * s,
        (side + Y * (t * 1.91).cos() * 0.32) * s,
        V::rgb(c),
        true,
    );
}

fn spray(m: &mut Mesh, p: V, span: f32, rng: &mut Noise, palette: [V; 3], grade: Grade) {
    let (count, size, ridges) = match grade {
        Grade::Base => (24, 0.48, false),
        Grade::Middle => (54, 0.31, false),
        Grade::Native if crate::lighting::get().lean => (36, 0.4, false),
        Grade::Native => (83, 0.239, true),
        Grade::Fine => (124, 0.199, true),
    };
    let [dark, middle, rim] = palette;
    for i in 0..count {
        let d = Z.offset(i as f32 * 2.39998);
        let tangent = Y.cross(d);
        let dist = rng.next().sqrt();
        let layer = rng.between(-0.37, 0.57);
        let tip = p + (d * dist + Y * (layer - 0.26 * dist)) * span;
        let high = (0.59 + layer * 0.87 + rng.between(-0.34, 0.16)).clamp(0., 1.);
        let tint = if high < 0.48 {
            dark.blend(middle, high / 0.48)
        } else {
            middle.blend(rim, (high - 0.48) / 0.52)
        };
        let scale = span * size * rng.between(0.71, 1.33);
        let along = d + Y * rng.between(-0.88, 0.55);
        let side = tangent + Y * rng.between(-0.33, 0.27);
        blade(m, tip, along * scale, side * scale, tint, ridges);
        if i % 3 == 0 && ridges {
            m.tri([p - side * 0.012, p + side * 0.012, tip], Y, 0x844328, 11.);
        }
    }
}

pub(super) fn maple(m: &mut Mesh, p: V, h: f32, seed: u32, palette: [u32; 3]) {
    let mut rng = Noise::seed(seed);
    let wood = 0x69352e;
    let dir = if p.0 < 0. { X } else { -X };
    let bend = |u: f32| {
        p + (Y * u + dir * (0.048 * (9. * u).sin() + 0.142 * u) + Z * (0.057 * (5.75 * u).sin()))
            * h
    };
    let trunk = (0..=9)
        .map(|i| {
            let t = i as f32 / 9.;
            (bend(t), h * (0.061 * (1. - t).powf(1.11) + 0.004))
        })
        .collect::<Vec<_>>();
    grove::bough(m, &trunk, 14, wood);
    for j in 0..11 {
        let d = X.offset(TAU * j as f32 / 11.);
        grove::bough(
            m,
            &[
                (bend(0.23), 0.022 * h),
                (p + (d * 0.057 + Y * 0.034) * h, 0.024 * h),
                (p + d * 0.142 * h - Y * 0.021, 0.004 * h),
            ],
            7,
            wood,
        );
    }
    for i in 0..15 {
        let u = i as f32 / 15.;
        let root = bend(0.21 + u * 0.69);
        let d = Z.offset(i as f32 * 2.399 + 2.);
        let side = Y.cross(d);
        let reach = h * rng.between(0.319, 0.442) * (1. - 0.67 * u);
        let split = root + d * 0.41 * reach + Y * rng.between(0.093, 0.18) * h;
        let elbow =
            split + d * 0.37 * reach + side * rng.between(-0.033, 0.061) * h + Y * 0.029 * h;
        let end = elbow + d * 0.28 * reach + Y * 0.042 * h;
        grove::bough(
            m,
            &[
                (root, 0.024 * h),
                (split, 0.016 * h),
                (elbow, 0.011 * h),
                (end, 0.005 * h),
            ],
            8,
            wood,
        );
        let mut groups = vec![(end, reach * 0.321 + 0.284)];
        for sign in [-1., 1.] {
            let stem = side * sign;
            let a = split + stem * h * 0.085 + Y * h * 0.076;
            let b = a + d * h * 0.069 + stem * h * 0.045 + Y * rng.between(0.041, 0.094) * h;
            let c = elbow + stem * 0.089 * h + d * h * 0.074 + Y * rng.between(-0.066, 0.089) * h;
            grove::bough(
                m,
                &[(split, 0.016 * h), (a, 0.009 * h), (b, 0.002 * h)],
                6,
                wood,
            );
            grove::bough(m, &[(elbow, 0.010 * h), (c, 0.002 * h)], 5, wood);
            groups.extend([
                (b, rng.between(0.084, 0.149) * h),
                (c, rng.between(0.079, 0.133) * h),
            ]);
        }
        m.patch(0.168, |m, grade| {
            for (j, &(p, r)) in groups.iter().enumerate() {
                let mut random = Noise::seed(seed + i * 2491 + j as u32 * 83901);
                spray(m, p, r, &mut random, palette.map(V::rgb), grade);
            }
        });
    }
}
