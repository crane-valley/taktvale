use super::*;
use std::f32::consts::{PI, TAU};

pub(super) fn footfalls(trip: &Trip<'_>, m: &mut Mesh, step: &steps::Step, slot: usize) {
    for stamp in step.prints.iter().flatten() {
        let ticks = trip.at().saturating_sub(stamp.boundary);
        if !(2..=20).contains(&ticks) {
            continue;
        }
        let t = (ticks - 2) as f32 / 19.;
        let base = trip.chart.feet(stamp.at) + stamp.offset;
        let mut noise = Noise::seed(stamp.boundary.wrapping_mul(7583) ^ slot as u32);
        let width = (0.08 + 0.153 * t) * (0.88 + noise.next() * 0.24);
        for side in [-1., 1.] {
            let drift =
                stamp.direction.cross(Y) * (side * t * 0.19) - stamp.direction * (0.08 + 0.217 * t);
            let p = base + drift;
            m.puffs.push(Puff {
                center: V(p.0, trip.ground(p.0, p.2) + 0.064 + 0.111 * t, p.2),
                width: width * 1.34,
                height: width * 0.77,
                tint: V(0.96, 0.69, 0.35),
                phase: noise.between(1., 22.) + t,
                opacity: 0.49 * (1. - t).powi(2),
            });
        }
        for _ in 0..4 {
            let h = noise.between(-0.36, 0.36);
            let dir = stamp.direction;
            let drift = dir.cross(Y) * h - dir * noise.between(0.31, 0.87);
            let center = base + drift * t;
            let ground = trip.ground(center.0, center.2);
            let lift = 0.034 + noise.between(0.07, 0.235) * 4. * t * (1. - t);
            let p = V(center.0, ground + lift, center.2);
            let r = noise.between(0.016, 0.047) * (1. - t);
            let x = dir.cross(Y) * r;
            let y = (Y * (t * TAU).sin() + dir * (t * TAU).cos()) * r * 1.63;
            m.quad(
                [p - x, p + y, p + x, p - y],
                x.cross(y),
                noise.choice(&[0xd9a25b, 0xcb8045, 0xf3c959, 0xab852c]),
                PLANT,
            );
        }
    }
}

pub(super) fn reward(m: &mut Mesh, kind: Kind, p: V, age: u32, scale: f32, sparks: u16) {
    let tint = match kind {
        Kind::Stone => 0x65fadc,
        Kind::Berries => 0xff816f,
        _ => 0xffca69,
    };
    for i in 0..sparks.min(9) {
        let u = (age as f32 - 1.25 * i as f32) / 14.;
        if !(0.0..1.).contains(&u) {
            continue;
        }
        let dir = Z.offset(2.4 * i as f32 + u * 0.81);
        let at = p + dir * (0.12 + 0.251 * u) + Y * (u * 0.46 - 0.043);
        let r = 0.033 * scale * (PI * u).sin();
        if r < 0.001 {
            continue;
        }
        let d = Y * (r * 2.);
        m.taper(at - d, at, [0., r], 4, tint, GLOW);
        m.taper(at, at + d, [r, 0.], 4, 0xffedaf, GLOW);
    }
}

pub(super) fn work(trip: &Trip<'_>, m: &mut Mesh, contact: Contact, sparks: u16) {
    let Some(site) = trip.game().mission().land.sites.get(contact.site) else {
        return;
    };
    let t = trip.at().saturating_sub(contact.boundary) as f32 / 60.;
    let forge = site.kind == Kind::Forge;
    let life = if forge { 0.54 } else { 0.95 };
    if t >= life {
        return;
    }
    let p = trip.chart.cell(site.at) + Y * if forge { 0.643 } else { 0.426 };
    let fade = 1. - t / life;
    let heat = if forge { 0x9c4e14 } else { 0x90260b };
    if forge {
        m.taper(
            p,
            p + Y * (0.029 * fade),
            [0.174 * fade, 0.138 * fade],
            8,
            0x762306,
            25.,
        );
    }
    let mut rng = Noise::seed(0xf13e_9b61 ^ contact.boundary);
    for i in 0..sparks.min(36) {
        let angle = 2.4 * i as f32;
        let dir = Z.offset(angle);
        let age = t - rng.between(0., if forge { 0.053 } else { 0.245 });
        let speed = rng.between(0.38, 1.);
        let rise = rng.between(0.59, 1.);
        if age < 0. {
            continue;
        }
        let (at, velocity) = if forge {
            let v = (dir * (speed * 3.41) + Y * (rise * 4.65)) * 0.91;
            (p + v * age - Y * (8.5 * age * age), v - Y * (17. * age))
        } else {
            let spin = dir.offset(3.1 * age);
            (
                p + spin * (speed * (0.42 + age * 0.52)) + Y * (age * rise * 2.29),
                Y * 1.56 - spin.cross(Y),
            )
        };
        let width = fade * (0.011 + 0.012 * speed);
        m.taper(
            at - velocity * age.min(0.025),
            at,
            [0., width],
            4,
            heat,
            25.,
        );
        m.taper(at, at + velocity * 0.012, [width, 0.], 4, 0x966238, 25.);
    }
}
