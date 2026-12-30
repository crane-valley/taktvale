//! Time and lattice phase for the shared weather field.
use super::{LAYERS, SIDE, STEP, TAU, V};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Clock {
    Local(i64),
    World { tick: u64, cell: [i64; 3] },
}

pub(super) struct Pattern {
    pub x: [f32; SIDE],
    pub z: [f32; SIDE],
    pub height: [f32; LAYERS],
    pub vertical: [f32; LAYERS],
    pub offsets: [f32; 6],
}

// Use one turn per 2^64 units. Multiply the discrete rate by the full
// integer index before converting the signed remainder back to radians.
fn phase(index: u64, radians: f64) -> f32 {
    const STEP_RAD: f64 = std::f64::consts::TAU / 18446744073709551616.;
    let rate = (radians / STEP_RAD).round() as i64;
    ((index.wrapping_mul(rate as u64) as i64) as f64 * STEP_RAD) as f32
}

impl Pattern {
    pub fn new(clock: Clock, origin: V, seed: u32, along: V, speed: f32) -> Self {
        let seed_angle = |n: u32| ((seed.wrapping_mul(n) >> 8) as f32) * (TAU / 16777216.);
        let [sx, sz] = [seed_angle(0x9e3779b1), seed_angle(0xa0d98917)];
        // Retain the exact arithmetic of existing captures through the
        // last supported Fir Creek frame.
        if let Clock::Local(tick @ -1_000_000..=1_000_000) = clock {
            let t = tick as f32 / 60.;
            let dx = sx - t * along.0 * (0.57 + speed * 0.12);
            let dz = sz - t * along.2 * (0.57 + speed * 0.12);
            let axis = |cell: f32, drift| {
                std::array::from_fn(|i| (cell + i as f32) * STEP * TAU / 47. + drift)
            };
            let height = std::array::from_fn(|i| origin.1 * STEP + i as f32 * STEP);
            return Self {
                x: axis(origin.0, dx),
                z: axis(origin.2, dz),
                height,
                vertical: height.map(|y| y * 0.56),
                offsets: [0.3 * t, 0.82 * t, 0.29 * t, 1.02 * t, 0.58 * t, 2.1 * t],
            };
        }

        let (tick, anchor) = match clock {
            Clock::Local(tick) => (tick as u64, [0; 3]),
            Clock::World { tick, cell } => (tick, cell),
        };
        let rate = 0.57 + f64::from(speed) * 0.12;
        let axis = |cell: i64, angle: f32, direction: f32| {
            let drift = angle - phase(tick, f64::from(direction) * rate / 60.);
            std::array::from_fn(|i| {
                // A 1.25 m lattice repeats after 188 cells for a 47 m wave.
                let cycles = ((cell.rem_euclid(188) + i as i64) * 5) % 188;
                cycles as f32 * (TAU / 188.) + drift
            })
        };
        let [x, y, z] = std::array::from_fn(|i| anchor[i] + origin.array()[i] as i64);
        Self {
            x: axis(x, sx, along.0),
            z: axis(z, sz, along.2),
            height: std::array::from_fn(|i| y.saturating_add(i as i64).clamp(0, 8) as f32 * STEP),
            vertical: std::array::from_fn(|i| phase((y as u64).wrapping_add(i as u64), 0.7)),
            offsets: [0.3, 0.82, 0.29, 1.02, 0.58, 2.1].map(|r| phase(tick, r / 60.)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discrete_phase_matches_direct_waves_and_advances_at_the_last_tick() {
        for rate in [-2.37, -0.29, 0., 0.58, 2.1] {
            let step = rate / 60.;
            for t in [0, 120, 1_000_001, 16_777_217, 36_000_000, 1_u64 << 32] {
                let angle = t as f64 * step;
                let wave = f64::from(phase(t, step));
                assert!((wave.sin() - angle.sin()).abs() < 2e-7);
                assert!((wave.cos() - angle.cos()).abs() < 2e-7);
            }
            let before = f64::from(phase(u64::MAX - 1, step));
            let after = f64::from(phase(u64::MAX, step));
            assert!((after - before - step).sin().abs() < 2e-7);
        }
    }
}
