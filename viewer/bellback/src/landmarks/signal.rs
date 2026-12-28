//! Stateless visual responses to completed expedition inputs.
use super::{Form, Landmark};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::frontier::Progress;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Forge,
    Fire,
    Entry,
    Defeat,
    Return,
    Delivery,
    Freeze,
}

impl Event {
    fn input(self, progress: &Progress) -> Option<u32> {
        match self {
            Self::Forge => progress.gear,
            Self::Fire => progress.fire,
            Self::Entry => progress.entered,
            Self::Defeat => progress.defeat,
            Self::Return => progress.returned,
            Self::Delivery => progress.delivered,
            Self::Freeze => progress.frozen,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    pub on: Event,
    #[serde(default)]
    pub delay_ticks: u16,
    #[serde(default)]
    pub rise_ticks: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Pending,
    Waiting,
    Rising,
    Active,
}

#[derive(Clone, Copy)]
pub(super) struct Drive {
    input: Option<u32>,
    phase: Phase,
    pub age: Option<u32>,
    pub amount: f32,
    pub cycle_ticks: f32,
}

const PERIOD: u32 = 552;

impl Signal {
    pub fn valid(self) -> bool {
        self.delay_ticks <= 3600 && self.rise_ticks <= 600
    }
    fn sample(self, tick: u32, progress: &Progress) -> Drive {
        // Progress records input indices. The result of input n first exists at boundary n + 1.
        let input = self.on.input(progress).filter(|t| *t < tick);
        let age = input.and_then(|t| (tick - t - 1).checked_sub(u32::from(self.delay_ticks)));
        let rise = u32::from(self.rise_ticks);
        let (phase, amount, cycle_ticks) = match age {
            None if input.is_none() => (Phase::Pending, 0., 0.),
            None => (Phase::Waiting, 0., 0.),
            Some(elapsed) if elapsed < rise => {
                let t = elapsed as f32 / rise as f32;
                // Integrate smoothstep velocity so a seek lands on the same blade angle.
                let travel = elapsed as f32 * t * t * (1. - t * 0.5);
                (Phase::Rising, t * t * (3. - 2. * t), travel)
            }
            Some(elapsed) => {
                let travel = ((elapsed - rise) % PERIOD) as f32 + rise as f32 * 0.5;
                (Phase::Active, 1., travel)
            }
        };
        Drive {
            input,
            phase,
            age,
            amount,
            cycle_ticks: cycle_ticks % PERIOD as f32,
        }
    }
}

impl Drive {
    pub fn angle(self) -> f32 {
        std::f32::consts::TAU * self.cycle_ticks / PERIOD as f32
    }
}

impl Landmark {
    pub(super) fn drive(&self, tick: u32, history: &Progress) -> Drive {
        self.signal.map_or_else(
            || Drive {
                phase: Phase::Active,
                input: None,
                age: None,
                amount: 1.,
                cycle_ticks: (tick % PERIOD) as f32,
            },
            |signal| signal.sample(tick, history),
        )
    }

    pub fn signal_report(&self, tick: u32, history: &Progress) -> Option<Value> {
        let signal = self.signal?;
        let d = self.drive(tick, history);
        let mut value = json!({
            "on":signal.on, "phase":d.phase, "input":d.input,
            "start_boundary":d.input.map(|t|u64::from(t)+1+u64::from(signal.delay_ticks)),
            "age_ticks":d.age, "amount":d.amount,
        });
        if self.form == Form::Windmill {
            value["angle_deg"] = json!(d.angle().to_degrees());
        }
        Some(value)
    }
}

/// A short spray of sparks follows the shared wind at the lamp or hub.
pub(super) fn flare(
    mesh: &mut super::Mesh,
    at: super::V,
    wind: &crate::wind::Volume,
    age: u32,
    sparks: u16,
) {
    use crate::math::{X, Y, Z};
    use std::f32::consts::TAU;
    if age >= 96 || sparks == 0 {
        return;
    }
    let flow = wind.velocity(at);
    for i in 0..u32::from(sparks.min(36)) {
        let delay = i * 7 % 24;
        let Some(t) = age.checked_sub(delay) else {
            continue;
        };
        if t >= 72 {
            continue;
        }
        let u = t as f32 / 72.;
        let ray = Z.offset((i * 13 % 36) as f32 * (TAU / 36.));
        let radial = 1.15 + u * (1.65 + (i % 3) as f32 * 0.33);
        let h = u * (4.4 + (i % 5) as f32 * 0.6 - 3.3 * u);
        let pos = at + ray * radial + Y * h + flow * (0.42 * u * u);
        let r = (1. - u * u) * (0.046 + 0.012 * (i % 4) as f32);
        let trail = (Y * (1. - u * 1.3) + ray * 0.54) * r * 2.2;
        for axis in [X, Z] {
            mesh.quad(
                [pos + Y * r, pos + axis * r, pos - trail, pos - axis * r],
                Y,
                0xffac35,
                25.,
            );
        }
    }
}
