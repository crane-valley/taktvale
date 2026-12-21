//! A walk over a stepped bridge and two jumps across the eastern inlet.
mod architecture;
mod autumn;
mod garden;

use crate::{grove, landscape, math::*, mesh::*, stream::Grade};
use std::f32::consts::TAU;
use taktvale_action::room3::Room;

const ROOM: &str = include_str!("../../scenes/lotus.json");
pub const LEVEL: f32 = 0.;

pub fn matches(room: &Room) -> bool {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    *ID.get_or_init(|| Room::read(ROOM.as_bytes()).unwrap().layout_id()) == room.layout_id()
}

pub fn build(mut m: Mesh) -> Mesh {
    let room = Room::read(ROOM.as_bytes()).unwrap();
    m.pond = Some(LEVEL);
    m.sky();
    m.quad(
        [
            V(-175., LEVEL, -175.),
            V(175., LEVEL, -175.),
            V(175., LEVEL, 175.),
            V(-175., LEVEL, 175.),
        ],
        Y,
        0x258994,
        WATER,
    );
    landscape::mountains(&mut m, Y * 1.2);
    landscape::pavilion(&mut m, V(-6.35, 4.61, -23.8), 1.38, 4);
    landscape::pavilion(&mut m, V(18.6, 2.5, -20.), 1.64, 2);
    landscape::pavilion(&mut m, V(21.41, 1.69, 16.3), 1.32, 2);
    banks(&mut m);
    let mut rng = Noise::seed(9151);
    for s in room.space().solids() {
        let (a, b) = (metres(s.min, [0; 3]), metres(s.max, [0; 3]));
        match s.id {
            1..=5 => architecture::landing(&mut m, a, b, s.id, &mut rng),
            10..=25 => architecture::deck(&mut m, a, b, s.id - 10, &mut rng),
            70..=73 => {
                let foot = (a + b) * 0.5 - Y * (b.1 - a.1) * 0.5;
                let h = match s.id {
                    70 => 9.1,
                    71 => 8.32,
                    72 => 6.72,
                    _ => 7.83,
                };
                match s.id {
                    71 | 72 => garden::willow(&mut m, foot, h, s.id),
                    70 => autumn::maple(&mut m, foot, h, s.id, [0x8a1621, 0xe63614, 0xffab18]),
                    _ => autumn::maple(&mut m, foot, h, s.id, [0x861127, 0xd92b2c, 0xff8420]),
                }
            }
            _ => {}
        }
    }
    architecture::bridge(&mut m);
    architecture::gate(&mut m);
    garden::beds(&mut m);
    m
}

fn banks(m: &mut Mesh) {
    let mut seed = Noise::seed(521952);
    for i in 0_u32..26 {
        let a = TAU * i as f32 / 26.;
        let d = Z.offset(a);
        let side = d.cross(Y);
        let r = seed.between(6.3, 9.1);
        let distance = seed.between(23.5, 31.9);
        let level = seed.between(0.59, 2.94);
        let centre = d * distance;
        for j in -2..3 {
            let p = centre + side * (j as f32) * 1.52 - Y * 0.82;
            let high = level + seed.between(-0.5, 0.41);
            let top = p + Y * (0.82 + high);
            let span = r * seed.between(0.47, 0.79);
            m.taper(
                p - Y,
                top,
                [span * 1.33, span],
                8,
                seed.choice(&[0x73706b, 0x525651, 0x566666]),
                14.,
            );
            m.taper(
                top - Y * 0.07,
                top + Y * 0.11,
                [span * 1.024, span * 0.92],
                8,
                0x749445,
                TURF,
            );
            if j % 2 == 0 {
                let p = top - d * span * 0.37;
                grove::pine(m, p, seed.between(2.8, 7.76));
            }
        }
        if i.is_multiple_of(2) {
            let p = centre + Y * level - d * 2.6;
            let h = seed.between(5.3, 8.71);
            if matches!(i, 4 | 10 | 14 | 22) {
                autumn::maple(m, p, h, 71 + i, [0x8c261e, 0xe65110, 0xffc438]);
            } else {
                grove::maple(m, p, &mut seed, h);
            }
        }
        for j in 0..8 {
            let point = centre - d * r * 0.71 + side * (j as f32 - 4.) * 0.98;
            let tint = seed.choice(&[0x526165, 0x777979, 0x64715a, 0x749043]);
            m.stone(point, V(1.24, seed.between(0.33, 1.33), 1.39), 7, tint, 14.);
        }
        let foot = d * (distance + 18.);
        let p = foot + Y * seed.between(3.1, 14.41);
        landscape::crag(m, foot - Y * 3.5, p, r, i as f32);
        for k in 0..4 {
            let point = p + side * 1.6 * (k as f32 - 2.);
            grove::pine(m, point - Y * 0.48, seed.between(1.79, 4.1));
        }
    }
    for (x, z, y, s) in [
        (-6.35, -23.8, 4.61, 6.08),
        (18.6, -20., 2.5, 5.81),
        (21.41, 16.3, 1.69, 5.25),
    ] {
        let top = V(x, y, z);
        m.taper(top - Y * 8., top, [s * 1.44, s], 9, 0x526665, 14.);
        m.block(top - Y * 0.18, V(s * 1.4, 0.36, s * 1.4), 0x9a9584, STONE);
        for side in [-1., 1.] {
            let p = top + X * (s * side * 0.86) + Z * 0.61;
            grove::pine(m, p, seed.between(2.9, 5.4));
        }
    }
    for i in 0..22 {
        let p = V(-6.35, 4.61, -19.9) + V(0., -0.22, 0.32) * i as f32;
        m.block(p - Y * 0.28, V(3.15, 0.5, 0.61), 0xaaa391, STONE);
        for sign in [-1., 1.] {
            let foot = p + X * (1.72 * sign);
            m.rod(foot - Y * 5., foot, 0.43, 0x737469, STONE);
            if i % 4 == 0 {
                architecture::lamp(m, foot, 0.87, false);
            }
        }
    }
}

pub fn drift(m: &mut Mesh, t: f32, complete: bool) {
    let mut seed = Noise::seed(1093);
    for i in 0..24 {
        let d = Z.offset(TAU * i as f32 / 24.);
        let phase = seed.next() * TAU;
        let centre = d * seed.between(4.6, 9.5);
        let angle = t * 0.46 + phase;
        if centre.0.abs() < 2.44 || centre.2.abs() > 5.56 {
            continue;
        }
        let p = centre
            + V(
                0.27 * angle.cos(),
                0.091 + 0.013 * (1.83 * angle).sin(),
                angle.sin() * 0.27,
            );
        architecture::float(m, p, d.offset(0.16 * angle.sin()), complete, i % 2 == 0);
    }
    for i in 0..114 {
        let lateral = seed.between(-15., 15.);
        let offset = seed.between(-16., 13.);
        let w = seed.between(0.04, 0.105);
        let phase = i as f32 * 0.917 + t * seed.between(0.72, 1.8);
        let y = (seed.next() * 8. - t * seed.between(0.42, 0.87)).rem_euclid(8.);
        let p = V(lateral + phase.sin(), y, offset + phase.cos() * 0.39);
        let colour = seed.choice(&[0xe34821, 0xf17928, 0xfea731, 0xfadb91]);
        autumn::fall(m, p, phase, colour, w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crosses_the_bridge_and_returns_from_the_lake() {
        let room = Room::read(ROOM.as_bytes()).unwrap();
        let mut state = room.initial();
        let mut lit = vec![];
        let mut steps = 0;
        let mut jumps = 0;
        for &input in room.inputs() {
            let (next, events) = room.step(state, input).unwrap();
            assert!(!events.returned);
            if input.jump && state.body.support().is_some() {
                jumps += 1;
            }
            steps += events.contacts.iter().filter(|e| e.step_up > 0).count();
            for id in events.collected {
                lit.push((id, next.tick));
            }
            state = next;
        }
        assert_eq!(jumps, 2);
        assert!(steps >= 6);
        assert!(room.complete(state), "{lit:?}");
        assert_eq!(state.body.support(), Some(4));
        let mut s = room.initial();
        let mut returned = false;
        for _ in 0..160 {
            let (next, events) = room
                .step(
                    s,
                    taktvale_action::space3::Input {
                        x: 0,
                        z: 1,
                        jump: false,
                    },
                )
                .unwrap();
            s = next;
            if events.returned {
                assert_eq!(s.body, room.initial().body);
                returned = true;
                break;
            }
        }
        assert!(returned);
    }
}
