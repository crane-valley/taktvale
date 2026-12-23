//! Reconstruct small world-space details at any boundary, including reverse seeks.
mod hearth;
use std::f32::consts::TAU;
use taktvale_bellback::{
    journey::Trip,
    math::{V, X, Y, Z},
    mesh::{Mesh, Noise, PLANT},
    particles::{Source, Trigger},
    wind::Volume,
};

const EMBER: f32 = 25.;

pub fn paint(
    mesh: &mut Mesh,
    air: &Volume,
    boundary: u32,
    leaves: u16,
    sparks: u16,
    trip: Option<&Trip<'_>>,
) {
    let road = trip.filter(|t| !t.fighting());
    if road.is_some() {
        for puff in &mut mesh.puffs {
            puff.center = puff.center + air.velocity(puff.center) * puff.width * 0.19;
        }
    }
    for i in 0..mesh.sources.len() {
        let hit = mesh.sources[i];
        if hit.kind.hit() && sparks > 0 {
            burst(mesh, air, hit, sparks);
        } else if road.is_some()
            && matches!(hit.kind, Trigger::Hearth | Trigger::Forge | Trigger::Steam)
        {
            hearth::paint(mesh, air, hit, sparks.min(36));
        } else if Trigger::Fire.accepts(hit.kind) {
            fire(mesh, air, hit, sparks.min(36));
        }
    }
    let mut rng = Noise::seed(0x9d9e_bbc1);
    let now = boundary as f32 / 60.;
    for _ in 0..leaves {
        let period = rng.between(5., 11.);
        let fall = (now / period + rng.next()).fract();
        let mut seed = V(
            rng.between(-15., 15.),
            (1. - fall) * 8.,
            rng.between(-15., 15.),
        );
        if let Some(t) = road {
            let p = t.feet();
            let wrap = |v: f32, x: f32| x + (v - x + 15.).rem_euclid(30.) - 15.;
            seed.0 = wrap(seed.0, p.0);
            seed.2 = wrap(seed.2, p.2);
            seed.1 += t.ground(seed.0, seed.2);
        }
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
        if (road.is_none() && p.1 < 0.18) || scale < 0.005 {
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

fn fire(m: &mut Mesh, air: &Volume, f: Source, count: u16) {
    let t = f.elapsed as f32 / 60.;
    let drift = air.velocity(f.at);
    let mut rng = Noise::seed(0x97b6_10ce ^ f.key);
    let scale = f.scale;
    for index in 0..(9 + count) {
        let phase = rng.between(0., TAU);
        let angle = index as f32 * 2.4 + phase * 0.1;
        let radial = X * angle.cos() + Z * angle.sin();
        if index < 9 {
            let v = (t * rng.between(6., 10.) + phase).sin();
            let width = 0.145 + 0.048 * v;
            let base = f.at + radial * (0.18 * scale);
            let tip = base + (Y * (0.5 + 0.26 * v) + drift * 0.082 - radial * 0.14) * scale;
            let core = base.blend(tip, 0.46) + radial * (0.04 * scale);
            m.taper(
                base,
                core,
                [width * scale, 0.11 * scale],
                5,
                0xff7306,
                EMBER,
            );
            m.taper(core, tip, [0.11 * scale, 0.], 5, 0xd62502, EMBER);
        } else {
            let period = rng.between(0.43, 1.6);
            let age = (t + phase).rem_euclid(period);
            if age > t {
                continue;
            }
            let u = age / period;
            let v = drift * 0.38
                + radial * (0.28 + 0.26 * (age * 3.4 + phase).sin())
                + Y * (1.7 - u * 0.54);
            let a = f.at + (radial * 0.13 + v * age) * scale;
            let high = a + Y * (scale * 0.054);
            let w = 0.018 * scale * (1. - u);
            for d in [X, Z] {
                m.tri([a - d * w, high, a + d * w], Y, 0xff6809, EMBER);
            }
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
