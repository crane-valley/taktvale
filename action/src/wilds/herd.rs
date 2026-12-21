use super::{Body, Coord, Herd, Kind, MAX_HERD, Motion, RADIUS, SIDE, Walker};
use crate::space3::METRE;
const M: i32 = METRE as i32;
const ALERT: i32 = 8 * M;
const ALERT2: i64 = (ALERT as i64) * (ALERT as i64);

// A per-animal stream makes generation independent of page traversal order.
fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}
fn roll(seed: u32, id: u64, time: u32) -> u32 {
    mix(seed
        ^ mix(id as u32)
        ^ mix((id >> 32) as u32).rotate_left(11)
        ^ time.wrapping_mul(0x9e3779b9))
}
fn point(n: u32) -> Coord {
    [n & 65535, n >> 16].map(|a| 3 * M + (u64::from(a) * (SIDE - 6 * M) as u64 / 65536) as i32)
}
pub(super) fn populate([x, z]: Coord, seed: u32, count: u8) -> Vec<Body> {
    let number = (x + RADIUS) as u64 * (2 * RADIUS + 1) as u64 + (z + RADIUS) as u64;
    (0..count)
        .map(|i| {
            let id = 1024 + number * MAX_HERD as u64 + u64::from(i);
            let dice = roll(seed, id, 0);
            let kind = match mix(dice) % 5 {
                0 => Kind::Boar,
                1 | 2 => Kind::Hare,
                _ => Kind::Hart,
            };
            Body {
                id,
                kind,
                local: point(dice),
                heading: [0, -1],
                motion: Motion::Rest,
            }
        })
        .collect()
}
fn step(a: &mut Body, delta: Coord, speed: i32) {
    let scale = delta[0].abs().max(delta[1].abs());
    if scale == 0 {
        a.motion = Motion::Rest;
        return;
    }
    let speed = speed.min(scale);
    a.heading = delta.map(|v| v.signum() as i8);
    for (v, d) in a.local.iter_mut().zip(delta) {
        *v = (*v + d * speed / scale).clamp(M, SIDE - M);
    }
}
fn steer(a: &mut Body, seed: u32, tick: u32, observers: &[Coord]) -> bool {
    let [x, z] = a.local;
    let mut distance = ALERT2;
    let mut escape = None;
    for &[px, pz] in observers {
        let (dx, dz) = (x - px, z - pz);
        let d = i64::from(dx) * i64::from(dx) + i64::from(dz) * i64::from(dz);
        if d < distance {
            distance = d;
            escape = Some([dx, dz]);
        }
    }
    if let Some(mut delta) = escape {
        // This population stays in its home region. Turn along the edge.
        let parity = if a.id & 1 == 0 { 1 } else { -1 };
        for (v, pos) in delta.iter_mut().zip(a.local) {
            if (pos < 2 * M && *v < 0) || (pos > SIDE - 2 * M && *v > 0) {
                *v = 0;
            }
        }
        if delta == [0, 0] {
            delta = if (2 * M..SIDE - 2 * M).contains(&x) {
                [parity * M, 0]
            } else if (2 * M..SIDE - 2 * M).contains(&z) {
                [0, parity * M]
            } else {
                [SIDE / 2 - x, SIDE / 2 - z]
            };
        }
        a.motion = Motion::Flee;
        step(
            a,
            delta,
            match a.kind {
                Kind::Hart => 475,
                Kind::Hare => 544,
                _ => 348,
            },
        );
        return true;
    }
    let phase = tick + mix(a.id as u32) % 540;
    if phase % 540 < 240 {
        a.motion = Motion::Rest;
        return false;
    }
    let [tx, tz] = point(roll(seed, a.id, phase / 540 + 1));
    a.motion = Motion::Walk;
    step(
        a,
        [tx - x, tz - z],
        match a.kind {
            Kind::Hart => 119,
            Kind::Hare => 142,
            _ => 85,
        },
    );
    false
}
pub(super) fn advance(
    key: Coord,
    herd: &mut Herd,
    players: &[Walker],
    seed: u32,
    tick: u32,
) -> u64 {
    let mut observers = [[0; 2]; super::MAX_PATHS];
    let mut count = 0;
    let mut mask = herd.watchers;
    while mask != 0 {
        let index = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        let [x, z] = players[index].at;
        let pos = [x - key[0] * SIDE, z - key[1] * SIDE];
        if pos.iter().all(|v| (-ALERT..=SIDE + ALERT).contains(v)) {
            observers[count] = pos;
            count += 1;
        }
    }
    let mut fleeing = 0;
    for a in &mut herd.animals {
        fleeing += u64::from(steer(a, seed, tick, &observers[..count]));
    }
    fleeing
}
