//! One side of each headdress. The player mirrors the part about the crown.
use super::*;

pub(super) fn fox(m: &mut Form) {
    let outline = |t: f32| {
        curve(
            V(0., 0.013, 0.),
            V(0.115, 0.12, 0.008),
            V(0.193, 0.332, 0.081),
            t,
        )
    };
    for (w, h, z, paint) in [
        (1., 1., 0., INK),
        (0.94, 0.92, -0.012, SILK),
        (0.76, 0.82, -0.024, LINEN),
        (0.54, 0.62, -0.034, CORD),
    ] {
        m.rings(
            14,
            7,
            |k, a| {
                let t = k as f32 / 6.;
                let taper = 1. - t * t * 0.96;
                let u = t * h;
                outline(u)
                    + V(
                        0.117 * w * a.cos() * taper,
                        -0.038 * a.cos() * taper + 0.044 * (1. - h),
                        z + 0.066 * a.sin() * taper,
                    )
            },
            paint,
            true,
        );
    }
    for j in 0..3 {
        let p = V(0.172 + j as f32 * 0.022, 0.064 + j as f32 * 0.037, 0.);
        m.spine(
            &[
                (p - X * 0.09, 0.015),
                (p, 0.023),
                (p + V(0.068, 0.045, 0.039), 0.002),
            ],
            7,
            if j == 1 { BRASS } else { SILK },
        );
    }
    let q = V(0.044, 0.064, -0.078);
    m.jewel(q, X * 0.055, Y * 0.061, -Z * 0.028, BRASS);
    m.jewel(q - Z * 0.02, X * 0.033, Y * 0.043, -Z * 0.024, GEM);
    m.bend(0, |p| (p.1 / 0.33).powi(2));
}

pub(super) fn hare(m: &mut Form) {
    let at = |t: f32| {
        curve(
            V(0., 0.008, 0.),
            V(0.135, 0.32, 0.),
            V(0.109, 0.47, 0.182),
            t,
        )
    };
    for (w, h, z, paint) in [
        (0.088, 1., 0., INK),
        (0.081, 0.971, -0.008, LINEN),
        (0.048, 0.863, -0.017, GLAZE),
    ] {
        m.rings(
            12,
            14,
            |k, a| {
                let t = k as f32 / 13.;
                let s = 0.06 + (PI * (0.167 + 0.821 * t)).sin().max(0.).powf(0.46);
                at(t * h)
                    + V(
                        w * a.cos() * s,
                        -0.031 * a.sin() * s * t,
                        z + 0.045 * a.sin() * s,
                    )
            },
            paint,
            true,
        );
    }
    let p = at(0.26);
    m.ring(
        p,
        X * 0.087 - Y * 0.022,
        Z * 0.066 + Y * 0.009,
        0.013,
        14,
        BRASS,
    );
    m.ball(p + X * 0.087 - Y * 0.033, V(0.021, 0.031, 0.021), 9, GEM);
    m.bend(0, |p| (p.1 / 0.47).powi(2));
}

pub(super) fn hart(m: &mut Form) {
    for (path, paint) in [
        (
            &[
                (V(-0.018, 0.021, 0.), 0.04),
                (V(0.034, 0.096, 0.), 0.042),
                (V(0.18, 0.174, 0.009), 0.034),
                (V(0.27, 0.247, 0.043), 0.023),
                (V(0.322, 0.365, 0.073), 0.002),
            ][..],
            BRASS,
        ),
        (
            &[
                (V(0.18, 0.169, 0.009), 0.028),
                (V(0.184, 0.286, -0.01), 0.019),
                (V(0.143, 0.39, 0.006), 0.003),
            ][..],
            EDGE,
        ),
        (
            &[
                (V(0.225, 0.199, 0.027), 0.019),
                (V(0.36, 0.244, 0.), 0.014),
                (V(0.4, 0.321, 0.017), 0.002),
            ][..],
            EDGE,
        ),
        (
            &[
                (V(0.06, 0.103, 0.), 0.024),
                (V(0.043, 0.203, -0.062), 0.013),
                (V(0.01, 0.251, -0.079), 0.002),
            ][..],
            BRASS,
        ),
    ] {
        m.spine(path, 8, paint);
    }
    let bud = V(0.026, 0.047, -0.019);
    for k in 0..3 {
        let tip = [
            V(0.25, 0.154, -0.058),
            V(0.194, 0.017, -0.081),
            V(0.061, 0.162, -0.122),
        ][k];
        let stem = |u: f32| curve(bud, (bud + tip) * 0.5 + Y * 0.034, tip, u);
        let width = (tip - bud).cross(Z).unit();
        m.sheet(
            [7, 4],
            |u, v| {
                stem(u)
                    + (width * ((v - 0.5) * 0.114) + Z * (0.04 * (v - 0.5).abs())) * (PI * u).sin()
            },
            [GLAZE, SILK, JADE][k],
        );
        m.stroke(&samples(7, stem), 0.005, 4, LINEN);
    }
    m.ball(bud - Z * 0.061, V(0.034, 0.034, 0.034), 9, BRASS);
    m.bend(0, |p| (p.1 / 0.4).powi(2));
}

pub(super) fn moth(m: &mut Form) {
    for (tip, w) in [
        (V(0.305, 0.35, 0.024), 0.107),
        (V(0.315, 0.114, 0.038), 0.064),
    ] {
        let base = V(-0.024, 0.021, 0.);
        let side = (tip - base).cross(Z).unit();
        let shape = |u: f32, v: f32| {
            let half = (PI * u.powf(1.36)).sin().max(0.).powf(0.64) * w;
            base.blend(tip, u)
                + side * (half * v)
                + V(0., 0.028, -0.048) * (PI * u).sin()
                + Z * (v * v * 0.018)
        };
        m.sheet([12, 8], |u, v| shape(u, v * 2. - 1.), WINE);
        for s in [-1., 1.] {
            m.stroke(&samples(12, |u| shape(u, s)), 0.011, 6, INK);
            m.stroke(
                &samples(11, |u| shape(u, s * 0.8) - Z * 0.005),
                0.006,
                5,
                EDGE,
            );
            m.sheet(
                [8, 3],
                |u, v| shape(u * 0.65 + 0.092, s * v * 0.71) - Z * 0.006,
                LACQUER,
            );
        }
        let p = shape(0.62, 0.);
        m.oval(
            p,
            [side * (w * 0.6), tip.unit() * (w * 0.73), Z * 0.018],
            10,
            INK,
        );
        m.jewel(
            p - Z * 0.017,
            side * (w * 0.34),
            tip.unit() * (w * 0.56),
            -Z * 0.011,
            GEM,
        );
    }
    let whisker = V(0.078, 0.314, -0.046);
    m.stroke(
        &samples(7, |t| {
            curve(V::default(), Y * 0.222 - X * 0.019, whisker, t)
        }),
        0.009,
        6,
        BRASS,
    );
    m.ball(whisker, V(0.03, 0.038, 0.03), 9, LINEN);
    m.bend(0, |p| (p.0 / 0.343).powi(2));
}
