//! Visual offsets at the recorded phase of a guardian attack.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use taktvale_action::{
    frontier::{Game, Stage},
    hunt::{Move, Pattern},
};
use taktvale_bellback::battle::models::GuardianPose;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Phase {
    #[default]
    Windup,
    Active,
    Recovery,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    pub(crate) phase: Phase,
    pub(crate) percent: u8,
    #[serde(default)]
    pub(crate) turn_deg: i16,
    #[serde(default)]
    pub(crate) pitch_deg: i16,
    #[serde(default)]
    pub(crate) jaw_deg: i16,
    #[serde(default)]
    pub(crate) bell_deg: i16,
    #[serde(default)]
    pub(crate) lift_percent: i16,
}

impl Key {
    fn order(&self) -> u32 {
        let base = match self.phase {
            Phase::Windup => 0,
            Phase::Active => 100,
            Phase::Recovery => 200,
        };
        base + u32::from(self.percent)
    }

    fn time(&self, action: Move) -> u32 {
        let (start, length) = match self.phase {
            Phase::Windup => (0, action.windup),
            Phase::Active => (action.windup, action.active),
            Phase::Recovery => (action.windup + action.active, action.recovery),
        };
        u32::from(start) * 100 + u32::from(length) * u32::from(self.percent)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            self.percent <= 100 && (1..300).contains(&self.order()),
            "Use 0 to 100 percent inside the attack. Its two endpoints are fixed"
        );
        ensure!(
            self.turn_deg.unsigned_abs() <= 30
                && self.pitch_deg.unsigned_abs() <= 18
                && self.jaw_deg.unsigned_abs() <= 24
                && self.bell_deg.unsigned_abs() <= 20
                && self.lift_percent.unsigned_abs() <= 100,
            "Guardian pose exceeds joint limits"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Score {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) sweep: Vec<Key>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) crash: Vec<Key>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) ripple: Vec<Key>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Sample {
    pattern: Pattern,
    start: u32,
    phase: Phase,
    phase_tick: u16,
    phase_ticks: u16,
    pub offset: GuardianPose,
}

impl Score {
    pub fn check(&self) -> Result<()> {
        let tracks = [&self.sweep, &self.crash, &self.ripple];
        ensure!(
            tracks.iter().any(|t| !t.is_empty()),
            "Expected a guardian key"
        );
        for keys in tracks {
            ensure!(keys.len() <= 16, "Use at most 16 keys per attack type");
            for key in keys {
                key.check()?;
            }
            ensure!(
                keys.windows(2).all(|k| k[0].order() < k[1].order()),
                "Guardian keys must be strictly ordered across phases"
            );
        }
        Ok(())
    }

    pub fn sample(&self, game: &Game, lag: u8) -> Option<Sample> {
        let h = game.hunt();
        let state = h.state();
        if game.state().stage != Stage::Encounter || state.boss.hp == 0 {
            return None;
        }
        let cast = state.boss.cast?;
        let age = state
            .tick
            .checked_sub(cast.start + 1)?
            .checked_sub(u32::from(lag))?;
        self.pose(h.pattern(cast.index), cast.start, age)
    }

    fn pose(&self, action: Move, start: u32, age: u32) -> Option<Sample> {
        let keys = match action.kind {
            Pattern::Sweep => &self.sweep,
            Pattern::Crash => &self.crash,
            Pattern::Ripple => &self.ripple,
        };
        if keys.is_empty() || age >= action.duration() {
            return None;
        }
        let tick = age as u16;
        let (phase, phase_tick, phase_ticks) = if tick < action.windup {
            (Phase::Windup, tick, action.windup)
        } else if tick < action.windup + action.active {
            (Phase::Active, tick - action.windup, action.active)
        } else {
            (
                Phase::Recovery,
                tick - action.windup - action.active,
                action.recovery,
            )
        };

        let now = age * 100;
        let split = keys.partition_point(|k| k.time(action) <= now);
        let a = keys[..split].last().copied().unwrap_or_default();
        let b = keys.get(split).copied().unwrap_or(Key {
            phase: Phase::Recovery,
            percent: 100,
            ..Default::default()
        });
        let from = a.time(action);
        let span = b.time(action) - from;
        // Keep the schedule reproducible on both hosts. Zero slope at each key prevents a snap.
        let x = i64::from(now - from) * 10_000 / i64::from(span);
        let weight = x * x * (30_000 - 2 * x) / 100_000_000;
        let blend = |l: i16, r: i16| {
            (i64::from(l) * (10_000 - weight) + i64::from(r) * weight) as f32 / 10_000.
        };
        Some(Sample {
            pattern: action.kind,
            start,
            phase,
            phase_tick,
            phase_ticks,
            offset: GuardianPose {
                turn_deg: blend(a.turn_deg, b.turn_deg),
                pitch_deg: blend(a.pitch_deg, b.pitch_deg),
                jaw_deg: blend(a.jaw_deg, b.jaw_deg),
                bell_deg: blend(a.bell_deg, b.bell_deg),
                lift_percent: blend(a.lift_percent, b.lift_percent),
            },
        })
    }
}

#[cfg(test)]
mod tests;
