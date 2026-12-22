//! Reconstruct small world-space details at any boundary, including reverse seeks.
use std::f32::consts::TAU;
use taktvale_bellback::{
    math::{V, X, Y, Z},
    mesh::{Mesh, Noise, PLANT},
    particles::{Source, Trigger},
    wind::Volume,
};

const EMBER: f32 = 25.;

pub fn paint(mesh: &mut Mesh, air: &Volume, boundary: u32, leaves: u16, sparks: u16) {
    for i in 0..mesh.sources.len() {
        let hit = mesh.sources[i];
        if hit.kind.hit() && sparks > 0 {
            burst(mesh, air, hit, sparks);
        }
    }
    let mut rng = Noise::seed(0x9d9e_bbc1);
    let now = boundary as f32 / 60.;
    for _ in 0..leaves {
        let period = rng.between(5., 11.);
        let fall = (now / period + rng.next()).fract();
        let seed = V(
            rng.between(-15., 15.),
            (1. - fall) * 8.,
            rng.between(-15., 15.),
        );
        let phase = fall * TAU * 3. + rng.between(0., TAU);
        let drift = air.velocity(seed);
        let delta = V(
            phase.sin() * 0.65,
            (phase * 2.).cos() * 0.12,
            phase.cos() * 0.49,
        );
        let p = seed + delta + drift * (0.23 + fall * 0.5);
        let tint = rng.choice(&[0xce2508, 0xfc7708, 0xffbe21, 0xe7460c, 0xffd674]);
        let scale = rng.between(0.064, 0.155) * ((1. - fall) * 12.).min(fall * 9.).min(1.);
        if p.1 < 0.18 || scale < 0.005 {
            continue;
        }
        let dir = V(0.88, (phase * 1.6).sin(), 0.).offset(phase).unit() * scale;
        let side = dir.cross(Y).unit() * scale;
        let v = side * ((phase * 2.5).sin() * 0.60) + Y * (scale * (phase * 2.5).cos() * 0.47);
        let base = p - dir * 0.79;
        for d in [v, -v] {
            let ridge = p + d * 0.29;
            mesh.tri([base, p + d * 0.66, ridge], Y, tint, PLANT);
            mesh.tri([p - d * 0.12, d + p + dir * 0.41, ridge], Y, tint, PLANT);
            mesh.tri([p, ridge, p + dir * 1.18], Y, tint, PLANT);
        }
    }
}

fn burst(mesh: &mut Mesh, air: &Volume, source: Source, count: u16) {
    let age = source.elapsed as f32;
    if age >= 24. {
        return;
    }
    let axis = source.axis;
    let cross = axis.cross(if axis.1.abs() < 0.88 { Y } else { Z }).unit();
    let up = axis.cross(cross);
    let mut rng = Noise::seed(source.key ^ 0x088b_cf44);
    let tint = match source.kind {
        Trigger::Shell => V(0.15, 0.91, 1.),
        Trigger::Body => V(1., 0.154, 0.042),
        _ => V(1., 0.50, 0.028),
    };
    let dt = age / 60.;
    for item in 0..count {
        let angle = item as f32 * 2.3999631 + rng.between(-0.29, 0.29);
        let radial = up * angle.sin() + cross * angle.cos();
        let ray = (axis * rng.between(0.14, 1.27) + radial).unit();
        let speed = rng.between(5.5, 18.);
        let spread = rng.between(0.38, 1.32);
        let phase = age / rng.between(7., 24.);
        let width = rng.between(0.012, 0.031);
        let stretch = rng.between(0.055, 0.32);
        if phase >= 1. {
            continue;
        }
        let gain = (1. - phase) * source.scale;
        let v = ray * (speed * source.scale);
        let p = source.at + axis * (0.39 * source.scale) + ray * (spread * source.scale);
        let at = p + v * (dt * (1. - phase * 0.45)) - Y * (7.1 * dt * dt)
            + air.velocity(p) * (dt * 0.32);
        if at.1 < 0.06 {
            continue;
        }
        let direction = (v * (1. - phase * 0.9) - Y * (14.2 * dt)).unit();
        let right = direction
            .cross(if direction.1.abs() < 0.95 { Y } else { X })
            .unit();
        let flat = right.cross(direction);
        let long = direction * ((stretch * gain).max(width));
        let bright = V(1.0, 0.91, 0.53).blend(tint, phase);
        for width in [right * (width * gain), flat * (width * gain)] {
            for (pos, colour) in [
                (at - long, tint * 0.48),
                (at + width, tint),
                (at + long * 0.32, bright),
                (at + long * 0.32, bright),
                (at - width, tint),
                (at - long, tint * 0.48),
            ] {
                mesh.vertex(pos, direction, colour, EMBER);
            }
        }
    }
}
