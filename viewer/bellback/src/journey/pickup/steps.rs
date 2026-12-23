use super::*;
use std::f32::consts::TAU;

// The trail can advance several inputs between two pictures. Track distance and
// footfalls here so pausing, replaying a prefix and skipping frames agree.
#[derive(Clone, Copy)]
pub(super) struct Print {
    pub boundary: u32,
    pub at: Cell,
    pub offset: V,
    pub direction: V,
}

#[derive(Default)]
pub(super) struct Step {
    at: Option<Cell>,
    yaw: Option<f32>,
    pub turn: f32,
    pub speed: f32,
    pub still: u32,
    phase: f32,
    pub prints: [Option<Print>; 2],
}

pub(super) fn angle(a: f32, b: f32, w: f32) -> f32 {
    a + (b - a).sin().atan2((b - a).cos()) * w
}

fn period(slot: usize) -> f32 {
    [2.86, 3.04, 2.77, 2.95][slot]
}

impl Step {
    pub fn advance(&mut self, game: &Game, slot: usize) {
        let state = game.state();
        let at = state.team[slot].at;
        let last = self.at.replace(at).unwrap_or_else(|| {
            self.phase = [0.14, 0.41, 0.76, 0.33][slot];
            if state.tick == 1 {
                frontier::units(game.mission().spawn[slot])
            } else {
                at
            }
        });
        let [x, z] = std::array::from_fn(|i| {
            (i64::from(at[i]) - i64::from(last[i])) as f32 / frontier::M as f32
        });
        let distance = x.hypot(z);
        let strength = (distance * 8.).min(1.);
        self.speed += (strength - self.speed) * if strength > self.speed { 0.32 } else { 0.27 };
        self.turn *= 0.76;
        self.still = if distance < 0.0001 {
            (self.still + 1).min(24)
        } else {
            self.still.saturating_sub(3)
        };
        if distance < 0.0001 {
            return;
        }
        let heading = (-x).atan2(-z);
        let previous = self.yaw.unwrap_or(heading);
        let next = angle(previous, heading, 0.27);
        self.yaw = Some(next.sin().atan2(next.cos()));
        self.turn += (next - previous) * 0.24;
        let travel = period(slot);
        let f = (-Z).offset(next);
        let old = self.phase;
        self.phase = (old + distance / travel).fract();
        for (i, sign) in [-1., 1.].into_iter().enumerate() {
            let fraction = i as f32 * 0.5;
            let u = (self.phase + fraction).fract();
            if u < (old + fraction).fract() {
                self.prints[i] = Some(Print {
                    boundary: state.tick,
                    at,
                    direction: f,
                    offset: f.cross(Y) * (0.149 * sign) + f * (travel * (0.105 - u)),
                });
            }
        }
    }

    pub fn face(&mut self, site: Cell) {
        if let Some(from) = self.at {
            let to = frontier::units(site);
            let [x, z] = std::array::from_fn(|i| (i64::from(from[i]) - i64::from(to[i])) as f32);
            if x != 0. || z != 0. {
                self.yaw = Some(x.atan2(z));
            }
        }
    }

    pub fn facing(&self, walker: &Walker) -> f32 {
        self.yaw.unwrap_or(walker.yaw)
    }
    pub fn cycle(&self) -> f32 {
        (self.phase - 0.105) * TAU
    }

    pub fn boot(
        &self,
        trip: &Trip<'_>,
        slot: usize,
        index: usize,
        walker: &Walker,
        work: f32,
    ) -> (V, [V; 3]) {
        let floor = walker.feet;
        let sign = if index == 0 { -1. } else { 1. };
        let u = (self.phase + index as f32 * 0.5).fract();
        let travel = period(slot);
        let swing = ((u - 0.21) / 0.79).max(0.);
        let flight = (swing * TAU * 0.5).sin();
        let drive = self.speed * (1. - work * 0.93);
        let yaw = self.facing(walker);
        let forward = (-Z).offset(yaw);
        let lifted = if swing == 0. {
            0.
        } else {
            flight * flight * (0.254 + 0.126 * (TAU * swing).sin())
        };
        // The planted half-stride moves back by the exact distance travelled.
        let advance = if u <= 0.21 {
            travel * (0.105 - u)
        } else {
            travel * (0.21 * (ease(swing) - 0.5) - 0.064 * (TAU * swing).sin())
        };
        let planted = if u < 0.21
            && let Some(mark) = self.prints[index]
        {
            trip.chart.feet(mark.at) + mark.offset
        } else {
            floor + forward.cross(Y) * (sign * 0.149) + forward * advance
        };
        let at = floor + X.offset(walker.yaw) * (sign * (0.147 + work * 0.052))
            - (-Z).offset(walker.yaw) * (sign * (0.053 + 0.111 * work));
        let p = at.blend(planted, drive);
        let toe = angle(walker.yaw, yaw, drive) - sign * (0.103 + 0.25 * work);
        let pitch = drive * flight * (-0.85 * (TAU * swing).sin() - 0.33);
        let (sn, cs) = pitch.sin_cos();
        let back = Z.offset(toe);
        let ground = trip.ground(p.0, p.2);
        let ankle = V(
            p.0,
            ground + 0.119 + lifted * drive + 0.145 * (-sn).max(0.),
            p.2,
        );
        (
            ankle,
            [X.offset(toe), Y * cs + back * sn, back * cs - Y * sn],
        )
    }
}
