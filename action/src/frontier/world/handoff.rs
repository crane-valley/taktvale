//! One writer for a placed party, its shared stores and the paused valley.
pub mod quorum;
mod store;
pub use store::{advance, commit, create, export, inspect, offer};

use super::{Clock, Commands, Events, Result, WorldJournal, WorldSave};
use crate::{frontier::Stage, space3::METRE};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const VERSION: u8 = 1;
const CELL_METRES: i64 = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Region {
    pub cell: [i64; 2],
    pub clock: Clock,
}

fn region(world: &WorldJournal) -> Region {
    let [x, _, z] = world.anchor().origin().world();
    let state = world.game().state();
    // The sum of four world coordinates fits in i64. Divide only once so a
    // centroid a quarter unit west of a seam still belongs to the western cell.
    let cell = [x, z].map(|origin| origin * 4);
    let sum = state.team.iter().fold(cell, |[sx, sz], traveler| {
        [
            sx + i64::from(traveler.at[0]),
            sz + i64::from(traveler.at[1]),
        ]
    });
    Region {
        cell: sum.map(|v| v.div_euclid(4 * CELL_METRES * METRE)),
        clock: if state.stage == Stage::Encounter {
            Clock::Encounter
        } else {
            Clock::Wildlife
        },
    }
}

fn writer(region: Region, generation: u32) -> String {
    let [x, z] = region.cell;
    let realm = match region.clock {
        Clock::Wildlife => "valley",
        Clock::Encounter => "court",
    };
    format!("{realm}/{x}/{z}@{generation}")
}

#[derive(Debug, Serialize)]
pub struct Frame {
    pub boundary: u32,
    pub world_tick: String,
    pub writer: String,
    pub region: Region,
    pub generation: u32,
    pub ownership: String,
    pub tip: String,
    pub world: Value,
    pub run: Value,
    pub clocks: [u32; 2],
    pub positions: [crate::space3::Position; 4],
    pub wildlife: String,
    pub encounter: Value,
}

impl Frame {
    fn capture(
        world: &WorldJournal,
        region: Region,
        generation: u32,
        history: &Sha256,
        save: &WorldSave,
    ) -> Result<Self> {
        let game = world.game();
        Ok(Self {
            boundary: game.state().tick,
            world_tick: world.world_tick().0.to_string(),
            writer: writer(region, generation),
            region,
            generation,
            ownership: format!("{:x}", history.clone().finalize()),
            tip: save.digest().to_owned(),
            world: save.summary(),
            run: game.report(),
            clocks: [game.wildlife().tick(), game.hunt().state().tick],
            positions: world.valley_positions()?,
            wildlife: game.wildlife().digest(),
            encounter: json!(game.hunt().state()),
        })
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Index {
    pub count: u32,
    pub first: Option<u32>,
    pub previous: Option<u32>,
    pub next: Option<u32>,
}

impl Index {
    fn add(&mut self, tick: u32, selected: u32) {
        self.count += 1;
        self.first.get_or_insert(tick);
        if tick < selected {
            self.previous = Some(tick);
        } else if tick > selected {
            self.next.get_or_insert(tick);
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Receipt {
    pub boundary: u32,
    pub world_tick: String,
    pub writer: String,
    pub tip: String,
    pub receipt: String,
}

fn checksum(domain: &[u8], data: impl Serialize) -> String {
    let mut hash = Sha256::new();
    hash.update(domain);
    hash.update(serde_json::to_vec(&data).unwrap());
    format!("{:x}", hash.finalize())
}

#[derive(Debug, Serialize)]
pub struct Handoff {
    pub version: u8,
    pub cell_metres: i64,
    pub index: Index,
    pub before: Option<Frame>,
    pub after: Frame,
    pub commands: Option<Commands>,
    pub events: Option<Events>,
    pub transfer: Option<Receipt>,
}

struct Replay {
    world: WorldJournal,
    previous: Option<WorldSave>,
    report: Handoff,
}

impl WorldSave {
    /// Inspect a resulting boundary in a fully verified record. The receipt
    /// identifies a reproducible transition and grants no write access.
    pub fn handoff(&self, boundary: u32) -> Result<Handoff> {
        Ok(self.regional_replay(boundary)?.report)
    }

    fn regional_replay(&self, boundary: u32) -> Result<Replay> {
        if boundary > self.expedition().tick {
            return Err("invalid_boundary");
        }
        let mut index = Index::default();
        let mut history = Sha256::new();
        history.update(b"taktvale-emberford-ownership-v1\0");
        history.update(CELL_METRES.to_le_bytes());
        let mut last = None;
        let mut previous = None;
        let mut before = None;
        let mut after = None;
        let mut events = None;
        let world = self.replay(|world, row| {
            let tick = world.game().state().tick;
            let current = region(world);
            if last != Some(current) {
                if last.is_some() {
                    index.add(tick, boundary);
                }
                // Ending in the same square and generation need not imply
                // the same sequence of owners or the same effective ticks.
                history.update(serde_json::to_vec(&(tick, world.world_tick().0, current)).unwrap());
                last = Some(current);
            }
            // The mission input limit bounds the generation by MAX_TICKS + 1.
            if tick.checked_add(1) == Some(boundary) {
                let save = world.save()?;
                before = Some(Frame::capture(
                    world,
                    current,
                    index.count + 1,
                    &history,
                    &save,
                )?);
                previous = Some(save);
            } else if tick == boundary {
                after = Some(Frame::capture(
                    world,
                    current,
                    index.count + 1,
                    &history,
                    &world.save()?,
                )?);
                events = row.cloned();
            }
            Ok(())
        })?;
        let after = after.ok_or("invalid_boundary")?;
        let commands = boundary
            .checked_sub(1)
            .map(|t| self.expedition().at(t))
            .transpose()?;
        let transfer = before
            .as_ref()
            .filter(|old| old.region != after.region)
            .map(|old| {
                let receipt = checksum(
                    b"taktvale-emberford-handoff-v1\0",
                    (
                        boundary,
                        &old.writer,
                        &old.tip,
                        &after.writer,
                        &after.tip,
                        &after.ownership,
                        commands,
                        &events,
                    ),
                );
                Receipt {
                    boundary,
                    world_tick: after.world_tick.clone(),
                    writer: after.writer.clone(),
                    tip: after.tip.clone(),
                    receipt,
                }
            });
        Ok(Replay {
            world,
            previous,
            report: Handoff {
                version: VERSION,
                cell_metres: CELL_METRES,
                index,
                before,
                after,
                commands,
                events,
                transfer,
            },
        })
    }
}
