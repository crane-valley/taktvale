//! A placed Emberford journal. The local simulation stays on its original clocks.
#[cfg(taktvale_suite)]
pub mod handoff;
mod record;
pub use record::{MAX_WORLD_SAVE, WorldSave};

use super::{Commands, Events, Game, Journal, Result, land};
use crate::space3::{
    LocalPosition, LocalTick, METRE, Position, REGION, TickSpan, WorldAnchor, WorldTick,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Wildlife,
    Encounter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Interval {
    pub clock: Clock,
    pub span: TickSpan,
}

/// The inner journal is read-only to callers. Every new input must be checked
/// against the world clock before it is admitted to the expedition.
pub struct WorldJournal {
    journal: Journal,
    anchor: WorldAnchor,
    first_tick: WorldTick,
}

fn height_units(cm: i32) -> i32 {
    let cm = i64::from(cm);
    ((cm * METRE + 50 * cm.signum()) / 100) as i32
}

impl WorldJournal {
    /// Reserve the valley's entire XZ domain and terrain height range, including
    /// tiles the party has yet to visit. This check applies to every placement.
    pub fn new(journal: Journal, anchor: WorldAnchor, first_tick: WorldTick) -> Result<Self> {
        let game = journal.game();
        first_tick
            .0
            .checked_add(u64::from(game.state().tick))
            .ok_or("world_tick_overflow")?;
        let radius = i64::from(game.mission().land.radius);
        let low = -radius * REGION;
        let high = (radius + 1) * REGION - 1;
        for (xz, cm) in [(low, land::MIN_HEIGHT_CM), (high, land::MAX_HEIGHT_CM)] {
            let value = i32::try_from(xz).map_err(|_| "world_bounds")?;
            anchor
                .world_position(LocalPosition([value, height_units(cm), value]))
                .map_err(|_| "world_bounds")?;
        }
        Ok(Self {
            journal,
            anchor,
            first_tick,
        })
    }

    pub(super) fn local(&self) -> &Journal {
        &self.journal
    }

    pub fn game(&self) -> &Game {
        self.journal.game()
    }

    pub fn anchor(&self) -> WorldAnchor {
        self.anchor
    }

    pub fn first_tick(&self) -> WorldTick {
        self.first_tick
    }

    /// State boundary before the next input. The constructor and step check
    /// the sum before making a later boundary observable.
    pub fn world_tick(&self) -> WorldTick {
        WorldTick(self.first_tick.0 + u64::from(self.game().state().tick))
    }

    /// During a fight these are the four positions in the paused valley.
    /// Combat positions remain in the encounter's local arena.
    pub fn valley_positions(&self) -> Result<[Position; 4]> {
        let game = self.game();
        let [a, b, c, d] = game.state().team.map(|traveler| {
            let [x, z] = traveler.at;
            let y = height_units(game.mission().land.elevation(traveler.at));
            self.anchor
                .world_position(LocalPosition([x, y, z]))
                .map_err(|_| "world_bounds")
        });
        Ok([a?, b?, c?, d?])
    }

    /// Both mission rulesets allow one encounter. Its entry input belongs to the
    /// valley and its return input belongs to the fight. Rebuild actual spans
    /// from the verified prefix, including when the save ends mid-fight.
    pub fn intervals(&self) -> Result<Vec<Interval>> {
        let game = self.game();
        let state = game.state();
        let wildlife = game.wildlife().tick();
        let combat = game.hunt().state().tick;
        let before = state.progress.entered.map_or(wildlife, |tick| tick + 1);
        let mut cursor = self.first_tick;
        let mut intervals = Vec::with_capacity(3);
        for (clock, range) in [
            (Clock::Wildlife, 0..before),
            (Clock::Encounter, 0..combat),
            (Clock::Wildlife, before..wildlife),
        ] {
            if range.start == range.end {
                continue;
            }
            let span = TickSpan::new(cursor, LocalTick(range.start)..LocalTick(range.end))
                .ok_or("clock_mismatch")?;
            cursor = span.end_world();
            intervals.push(Interval { clock, span });
        }
        if cursor != self.world_tick() {
            return Err("clock_mismatch");
        }
        Ok(intervals)
    }

    pub fn step(&mut self, inputs: Commands) -> Result<Events> {
        if self.game().finished() {
            return Err("expedition_ended");
        }
        self.world_tick()
            .0
            .checked_add(1)
            .ok_or("world_tick_overflow")?;
        self.journal.step(inputs)
    }
}
