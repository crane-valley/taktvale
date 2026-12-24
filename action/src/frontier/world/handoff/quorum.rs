//! Three independent voters for one bounded, placed expedition.
//! The owner accepts game inputs from its private pipe or an optional local client.
mod monitor;
mod network;
mod replica;
mod roster;
mod route;
mod service;
#[cfg(test)]
mod tests;
mod transport;

pub use route::client::RegionClient;
pub use service::{ServeOptions, bootstrap, serve, serve_auto, serve_routed, serve_with};
pub use transport::{provision_players, provision_tls};

use super::{WorldJournal, WorldSave, checksum, region, writer};
use crate::{frontier::Input, party::invalid};
use roster::Roster;
use serde::{Deserialize, Serialize};
use std::io::Result;

const MAX_SLOTS: usize = 4096;
const MAX_BATCH: u32 = 4096;

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Member {
    A,
    B,
    C,
}

impl Member {
    fn parse(s: &str) -> Result<Self> {
        match s {
            "a" => Ok(Self::A),
            "b" => Ok(Self::B),
            "c" => Ok(Self::C),
            _ => Err(invalid("invalid_member")),
        }
    }

    fn peers(self) -> [Self; 2] {
        match self {
            Self::A => [Self::B, Self::C],
            Self::B => [Self::C, Self::A],
            Self::C => [Self::A, Self::B],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Advance(u32),
    Step([u8; 4]),
    Claim,
    Roster(Roster),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    parent: String,
    actor: Member,
    change: Change,
    owner: Member,
    boundary: u32,
    writer: String,
    tip: String,
}

impl Entry {
    // Two different rounds can choose the same entry. Transport and voting
    // evidence must not enter the next command's authority token.
    fn head(&self) -> String {
        checksum(b"taktvale-region-entry-v1\0", self)
    }
}

struct Active {
    head: String,
    owner: Member,
    generation: u32,
    writer: String,
    tape: WorldSave,
    roster: Option<Roster>,
}

impl Active {
    fn seed(cluster: &str, seed: &WorldSave) -> Result<(Self, WorldJournal)> {
        let replay = seed
            .regional_replay(seed.expedition().tick)
            .map_err(invalid)?;
        let frame = replay.report.after;
        Ok((
            Self {
                head: cluster.to_owned(),
                owner: Member::A,
                generation: frame.generation,
                writer: frame.writer,
                tape: seed.clone(),
                roster: None,
            },
            replay.world,
        ))
    }

    fn check(&self, actor: Member, change: Change) -> Result<()> {
        let allowed = match change {
            Change::Claim => actor != self.owner,
            _ => actor == self.owner,
        };
        if !allowed {
            return Err(invalid("wrong_owner"));
        }
        if let Change::Roster(roster) = change {
            roster.seats()?;
        }
        if let Change::Advance(until) = change {
            if self.roster.is_some() {
                return Err(invalid("player_input_required"));
            }
            let prefix = self.tape.expedition();
            if until <= prefix.tick || until > prefix.mission.ticks {
                return Err(invalid("invalid_boundary"));
            }
        }
        if let Change::Step(inputs) = change {
            if let Some(roster) = self.roster {
                roster.check_step(inputs)?;
            }
            for code in inputs {
                Input::unpack(code).map_err(invalid)?;
            }
        }
        Ok(())
    }

    /// Reopen and catch-up reuse one running simulation for the entire suffix.
    /// Each live voter also simulates the proposed input independently.
    fn run(
        &self,
        world: &mut WorldJournal,
        actor: Member,
        change: Change,
        destination: Member,
    ) -> Result<(Entry, Self)> {
        self.check(actor, change)?;
        let previous = region(world);
        match change {
            Change::Advance(until) => {
                if world.game().finished() {
                    return Err(invalid("expedition_ended"));
                }
                let stop = until.min(world.game().state().tick + MAX_BATCH);
                while world.game().state().tick < stop && !world.game().finished() {
                    world.step(world.game().scripted()).map_err(invalid)?;
                    if region(world) != previous {
                        break;
                    }
                }
            }
            Change::Step(codes) => {
                let mut inputs = super::Commands::default();
                for (input, code) in inputs.iter_mut().zip(codes) {
                    *input = Input::unpack(code).map_err(invalid)?;
                }
                world.step(inputs).map_err(invalid)?;
            }
            Change::Claim | Change::Roster(_) => {}
        }
        let current = region(world);
        let transfer = previous != current;
        let generation = self.generation + u32::from(transfer);
        let owner = if transfer {
            if destination == self.owner {
                return Err(invalid("missing_recipient"));
            }
            destination
        } else {
            actor
        };
        let tape = world.save().map_err(invalid)?;
        let entry = Entry {
            parent: self.head.clone(),
            actor,
            change,
            owner,
            boundary: tape.expedition().tick,
            writer: writer(current, generation),
            tip: tape.digest().to_owned(),
        };
        let next = Self {
            head: entry.head(),
            owner,
            generation,
            writer: entry.writer.clone(),
            tape,
            roster: match change {
                Change::Roster(roster) => Some(roster),
                _ => self.roster,
            },
        };
        Ok((entry, next))
    }

    fn replay(&self, world: &mut WorldJournal, entry: &Entry) -> Result<Self> {
        let (actual, next) = self.run(world, entry.actor, entry.change, entry.owner)?;
        if &actual != entry {
            return Err(invalid("entry_mismatch"));
        }
        Ok(next)
    }
}
