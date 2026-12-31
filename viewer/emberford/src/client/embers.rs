use crate::client::{
    math::*,
    mesh::*,
    particles::{Source, Trigger},
};
use std::f32::consts::{PI, TAU};

struct Born {
    age: f32,
    rng: Noise,
}

fn alive(s: &Source, count: u32, life: f32) -> impl Iterator<Item = Born> {
    let now = s.elapsed as f32 / 60. / life;
    let key = s.key;
    (0..count).filter_map(move |i| {
        let turns = now - i as f32 / count as f32;
        let seed = key.wrapping_mul(0x9e37_79b9) ^ (turns as u32).wrapping_mul(7919) ^ (i << 20);
        (turns >= 0.).then(|| Born {
            age: turns.fract(),
            rng: Noise::seed(seed),
        })
    })
}

fn flame(m: &mut Mesh, p: V, r: f32, tint: V) {
    let waist = p + Y * r * 0.8;
    m.taper_rgb(p, waist, [r * 0.3, r], 5, tint, GLOW);
    m.taper_rgb(waist, waist + Y * r * 2.6, [r, 0.], 5, tint * 0.9, GLOW);
}

fn fire(m: &mut Mesh, s: &Source) {
    let (hot, cool) = (V::rgb(0xffa630), V::rgb(0xf03c0c));
    for Born { age, mut rng } in alive(s, 13, 0.55) {
        let out = X.offset(rng.next() * TAU) * rng.between(0.02, 0.3);
        let sway = X * ((age * 5. + rng.next() * TAU).sin() * 0.07 * age);
        let at = s.at + (out * (1. - age * 0.7) + sway + Y * (age * 0.95 - 0.06)) * s.scale;
        let r = 0.135 * s.scale * (1. - age) * (0.35 + 0.65 * (age * 6.).min(1.));
        flame(m, at, r, hot.blend(cool, age));
    }
    for Born { age, mut rng } in alive(s, 9, 1.6) {
        let out = X.offset(rng.next() * TAU) * rng.between(0.05, 0.4);
        let curl = Z * ((age * 9. + rng.next() * TAU).sin() * 0.12);
        let at = s.at + (out * (0.5 + age) + curl + Y * (0.3 + age * 2.7)) * s.scale;
        let r = 0.017 * (1. - age);
        m.stone_rgb(at, V(r, r * 1.6, r), 4, hot.blend(cool, age), GLOW);
    }
    for Born { age, mut rng } in alive(s, 7, 3.2) {
        let drift = X * (0.7 * age * age) + Z.offset(rng.next() * TAU) * 0.13;
        let wide = (0.19 + 0.5 * age) * s.scale;
        m.puffs.push(Puff {
            center: s.at + (Y * (0.95 + age * 2.9) + drift) * s.scale,
            width: wide,
            height: wide,
            tint: V::rgb(0x6f6660),
            opacity: 0.2 * (PI * age).sin(),
            phase: rng.next() * TAU + age * 1.7,
        });
    }
}

fn steam(m: &mut Mesh, s: &Source) {
    for Born { age, mut rng } in alive(s, 7, 1.5) {
        let wide = (0.05 + 0.2 * age) * s.scale;
        m.puffs.push(Puff {
            center: s.at + (X * (0.05 + 0.24 * age) + Y * (age * 0.85)) * s.scale,
            width: wide,
            height: wide,
            tint: V::rgb(0xf2f0ea),
            opacity: 0.42 * (PI * age.sqrt()).sin(),
            phase: rng.next() * TAU + age,
        });
    }
}

fn burst(m: &mut Mesh, s: &Source) {
    let t = s.elapsed as f32 / 60.;
    let mut rng = Noise::seed(s.key);
    let side = s
        .axis
        .cross(if s.axis.1.abs() < 0.9 { Y } else { X })
        .unit();
    let up = side.cross(s.axis);
    let (hot, cool) = match s.kind {
        Trigger::Body => (0xffb38a, 0xe2371a),
        _ => (0xfff0b4, 0xff7a22),
    };
    for _ in 0..24 {
        let a = rng.next() * TAU;
        let way = s.axis * rng.between(0.35, 1.) + (side * a.cos() + up * a.sin()) * 0.8;
        let (speed, life) = (rng.between(2.4, 7.8), rng.between(0.2, 0.56));
        let age = t / life;
        if age >= 1. {
            continue;
        }
        let slow = 1. - 0.45 * age;
        let at = s.at + (way * (speed * t * slow) - Y * (4.6 * t * t)) * s.scale;
        let along = (way * (speed * slow) - Y * (9.2 * t)) * (0.024 * s.scale);
        let r = 0.021 * s.scale * (1. - age);
        let tint = V::rgb(hot).blend(V::rgb(cool), age);
        m.taper_rgb(at - along, at, [0., r], 4, tint, GLOW);
    }
    for i in 0..4 {
        let age = t / 0.58;
        let out = (side * (i as f32 * 1.9).cos() + up * (i as f32 * 1.9).sin()) * 0.3;
        let wide = (0.12 + 0.42 * age) * s.scale;
        m.puffs.push(Puff {
            center: s.at + (s.axis * 0.5 + out) * (age * s.scale),
            width: wide,
            height: wide,
            tint: V::rgb(0xb09a86),
            opacity: 0.28 * (1. - age).max(0.),
            phase: rng.next() * TAU,
        });
    }
}

pub fn draw(m: &mut Mesh) {
    for s in m.sources.clone() {
        match s.kind {
            Trigger::Steam => steam(m, &s),
            kind if kind.hit() => burst(m, &s),
            _ => fire(m, &s),
        }
    }
}
