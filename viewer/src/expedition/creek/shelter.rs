//! Taut panels, poles and stays generated around the camp anchor.
use super::{Site, ground::Geometry, scene::vec3, site::Instance};
use crate::math::{V, X, Y, Z};
use std::f32::consts::TAU;

fn pole(out: &mut Geometry, a: V, b: V, r: f32) {
    let axis = (b - a).unit();
    let x = axis.cross(if axis.1.abs() > 0.96 { X } else { Y }).unit();
    let z = axis.cross(x);
    out.grid(10, 3, |g, u, v| {
        let (s, c) = (u * TAU).sin_cos();
        let n = x * c + z * s;
        let p = a.blend(b, v) + n * (r * (1.08 - 0.12 * v));
        g.vertex(
            p,
            n,
            z * c - x * s,
            [u, (b - a).length() * v * 1.48],
            [0.; 3],
        );
    });
}
fn panel(u: f32, v: f32, side: f32) -> V {
    let z = (v - 0.5) * 2.62;
    let inward = 4. * u * (1. - u);
    let sag = 4. * v * (1. - v);
    let wrinkle = 0.003 * (u * 58. + z * 8.).sin() + 0.006 * (v * 37. + u * 11.).sin();
    let x = side * (1.47 * u - 0.14 * inward + wrinkle * inward);
    let height = 1.68 - 1.603 * u - sag * 0.057 * (1. - u) - inward * (0.096 - wrinkle);
    V(x, height, z + 0.05 * inward * (1. - 2. * v))
}
fn cushion(out: &mut Geometry, at: V, half: V, yaw: f32, channels: f32) {
    let skin = |u: f32, v: f32| {
        let (s, c) = (TAU * u).sin_cos();
        let curve = |t: f32| t.signum() * t.abs().powf(0.56);
        let end = (4. * v * (1. - v)).max(0.).powf(0.145);
        let crease = (v * TAU * channels + c * 0.4).cos();
        let knit = 0.94 - 0.29 * (crease * 0.5 + 0.5).powi(5) + 0.045 * (c * 16. + 25. * v).sin();
        let x = half.0 * (0.94 + 0.06 * knit) * curve(c) * end;
        let height = half.1 * curve(s) * knit * end;
        let z = half.2 * (2. * v - 1.);
        at + V(x, height, z).offset(yaw)
    };
    out.grid(40, 72, |g, u, v| {
        let p = skin(u, v);
        let a = (skin(u + 0.001, v.clamp(0.001, 0.999)) - skin(u - 0.001, v.clamp(0.001, 0.999)))
            .unit();
        let b = (skin(u, (v + 0.001).min(1.)) - skin(u, (v - 0.001).max(0.))).unit();
        g.vertex(p, a.cross(b).unit(), a, [u, v], [0.; 3]);
    });
}
fn bedding(mats: &mut Geometry, sleep: &mut Geometry, trim: &mut Geometry) {
    for (x, z, angle) in [(-0.52, -0.12, 0.038), (0.44, -0.07, -0.056)] {
        let offset = V(x, 0., z);
        let at = |y, z| offset + V(0., y, z).offset(angle);
        cushion(mats, at(0.083, 0.), V(0.425, 0.051, 1.1), angle, 3.);
        cushion(sleep, at(0.152, 0.14), V(0.393, 0.097, 0.91), angle, 10.);
        cushion(trim, at(0.185, -0.8), V(0.32, 0.11, 0.21), angle - 0.05, 2.);
    }
    let centre = V(-0.57, 0.294, 0.69);
    cushion(trim, centre, V(0.116, 0.138, 0.462), 1.68, 3.);
    for dir in [-1., 1.] {
        let p = centre + Z.offset(1.68) * (dir * 0.227);
        pole(mats, p - X * 0.021, p + X * 0.021, 0.127);
    }
}
fn tie(twine: &mut Geometry, p: V) {
    for j in 0..5 {
        let point = |i: f32| {
            let (s, c) = (TAU * i / 18.).sin_cos();
            p + V(s * 0.039, j as f32 * 0.008 + 0.005 * i / 18., c * 0.039)
        };
        for i in 0..18 {
            pole(twine, point(i as f32), point((i + 1) as f32), 0.0052);
        }
    }
}
pub fn build(site: &Site) -> Vec<(Geometry, &'static str, Instance)> {
    let camp = site.scene.camp;
    let yaw = camp.yaw.to_radians();
    let angle = yaw - 0.42;
    let at = site.fire + V(0.53, -0.138, -2.72).offset(yaw);
    let base = |kind| Instance::new(at, angle, 1., kind);
    let mut canvas = Geometry::default();
    let mut poles = Geometry::default();
    let mut cord = Geometry::default();
    let mut lining = Geometry::default();
    let mut sleep = Geometry::default();
    let mut trim = Geometry::default();
    for side in [-1., 1.] {
        canvas.grid(42, 58, |g, u, v| {
            let p = panel(u, v, side);
            let t = (panel(u + 0.001, v, side) - p).unit();
            let f = (panel(u, v + 0.001, side) - p).unit();
            g.vertex(
                p,
                f.cross(t) * side,
                t,
                [u, v],
                [4. * u * (1. - u) * 4. * v * (1. - v), 0., 0.],
            );
        });
        for k in [0., 0.5, 1.] {
            let a = panel(1., k, side);
            let b = V(side * 1.95, -0.06, a.2 + (k - 0.5) * 0.59);
            pole(&mut poles, b, b + V(0.08 * side, 0.21, 0.), 0.018);
            pole(&mut cord, a, b + Y * 0.14, 0.006);
        }
        for face in [-1., 1.] {
            canvas.grid(34, 34, |g, u, v| {
                let a = panel(u, if face > 0. { 1. } else { 0. }, side);
                let width = if face > 0. {
                    0.22 + 0.32 * (1. - u)
                } else {
                    1.
                };
                let height = a.1 - u.powi(9) * 0.056 * v;
                let fold = v * 0.025 * (u * 31. + v * 8.).cos();
                let p = V(
                    a.0 * (1. - width * v),
                    height,
                    a.2 + face * (fold - 0.075 * v),
                );
                g.vertex(p, Z * face, Y, [u, v], [u * v * 0.51, 0., 0.]);
            });
        }
    }
    for z in [-1.4, 1.4] {
        pole(&mut poles, V(0., -0.04, z), V(0., 1.81, z), 0.035);
        tie(&mut cord, V(0., 1.56, z));
        let pin = V(0., 0.025, z * 1.67);
        pole(
            &mut poles,
            pin - Y * 0.132,
            pin + Y * 0.104 + Z * (z * 0.029),
            0.018,
        );
        pole(
            &mut cord,
            V(0., 1.585, z),
            pin + Y * 0.059 + Z * (z * 0.021),
            0.006,
        );
    }
    pole(&mut poles, V(0., 1.67, -1.63), V(0., 1.67, 1.63), 0.045);
    lining.grid(32, 42, |g, u, v| {
        let q = V(
            (u - 0.5) * 2.94,
            0.048 + 0.008 * (v * 27. + u * 13.).sin(),
            (v - 0.5) * 2.58,
        );
        g.vertex(q, Y, X, [u, v], [0.; 3]);
    });
    bedding(&mut lining, &mut sleep, &mut trim);
    vec![
        (canvas, "linen", base(11).colour(vec3(camp.canvas))),
        (poles, "pine", base(1).colour(V(1.32, 0.99, 0.71))),
        (cord, "linen", base(1).colour(V(0.79, 0.68, 0.51))),
        (lining, "linen", base(16).colour(V(0.21, 0.171, 0.098))),
        (sleep, "linen", base(14).colour(V(0.153, 0.38, 0.355))),
        (trim, "linen", base(15).colour(V(0.78, 0.57, 0.365))),
    ]
}
