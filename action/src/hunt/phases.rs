use super::{Boss, Creature, Error};
use serde::{Deserialize, Deserializer, Serialize};

pub const MAX_SHIFTS: usize = 4;
pub const MAX_CYCLE: usize = 16;

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PhasePlan {
    pub opening: Vec<u8>,
    pub shifts: Vec<Shift>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shift {
    pub at_hp: u32,
    pub cycle: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Serialize, Eq, PartialEq)]
pub struct Rotation {
    /// Zero for the opening. Subsequent phases follow the authored order.
    pub phase: u8,
    /// Encounter input that started the first cast of this phase.
    pub since: u32,
    /// HP at selection, before that input's simultaneous contacts.
    pub entry_hp: u32,
    /// Zero-based ordinal of the latest cast in the phase.
    pub turn: u32,
}

impl PhasePlan {
    pub(super) fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Self>, D::Error> {
        Self::deserialize(d).map(Some)
    }

    pub(super) fn check(&self, creature: &Creature) -> Result<(), Error> {
        let cycle = |slots: &[u8]| {
            (1..=MAX_CYCLE).contains(&slots.len())
                && slots.iter().all(|&i| usize::from(i) < creature.moves.len())
        };
        if !cycle(&self.opening) {
            return Err(Error::Cycle);
        }
        if !(1..=MAX_SHIFTS).contains(&self.shifts.len()) {
            return Err(Error::PhaseThreshold);
        }
        let mut previous = creature.health;
        for shift in &self.shifts {
            if !(1..previous).contains(&shift.at_hp) {
                return Err(Error::PhaseThreshold);
            }
            if !cycle(&shift.cycle) {
                return Err(Error::Cycle);
            }
            previous = shift.at_hp;
        }
        Ok(())
    }
}

impl Creature {
    pub(super) fn select(&self, boss: &mut Boss, tick: u32) -> u32 {
        let Some(plan) = &self.phases else {
            return boss.pattern;
        };
        // Decide once, before the mark is placed. Hits during a tell must not
        // change its footprint, its timing or the target of an active cast.
        let phase = plan.shifts.partition_point(|s| boss.hp <= s.at_hp);
        let cycle = if phase == 0 {
            &plan.opening
        } else {
            &plan.shifts[phase - 1].cycle
        };
        let current = match boss.rotation {
            Some(prior) if usize::from(prior.phase) == phase => Rotation {
                turn: prior.turn + 1,
                ..prior
            },
            _ => Rotation {
                phase: phase as u8,
                since: tick,
                entry_hp: boss.hp,
                turn: 0,
            },
        };
        boss.rotation = Some(current);
        u32::from(cycle[current.turn as usize % cycle.len()])
    }
}
