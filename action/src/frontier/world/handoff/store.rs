//! The coordinator is the only publisher. A pending tape holds exactly one
//! extra input. Its predecessor is still the only confirmed checkpoint.
use super::{Frame, Receipt, Replay, VERSION, WorldSave, checksum, region};
use crate::{
    frontier::world::MAX_WORLD_SAVE,
    publication::{self, Files},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io, path::Path};

#[cfg(test)]
mod tests;

const NAME: &str = "regions.json";
const LIMIT: usize = MAX_WORLD_SAVE + 512;

fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Active,
    Prepared,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u8,
    phase: Phase,
    writer: String,
    ownership: String,
    tape: WorldSave,
    digest: String,
}

impl Record {
    fn checksum(&self) -> String {
        checksum(
            b"taktvale-emberford-regions-v1\0",
            (
                self.version,
                self.phase,
                &self.writer,
                &self.ownership,
                self.tape.digest(),
            ),
        )
    }

    fn read(files: &Files) -> io::Result<(Self, Replay)> {
        let data = files.read(NAME, LIMIT as u64)?;
        let record: Self = serde_json::from_slice(&data).map_err(|_| invalid("invalid_record"))?;
        if record.version != VERSION
            || serde_json::to_vec(&record)? != data
            || record.digest != record.checksum()
        {
            return Err(invalid("invalid_record"));
        }
        let replay = record
            .tape
            .regional_replay(record.tape.expedition().tick)
            .map_err(invalid)?;
        if record.writer != replay.active(record.phase)?.writer {
            return Err(invalid("wrong_writer"));
        }
        if record.ownership != replay.report.after.ownership {
            return Err(invalid("ownership_mismatch"));
        }
        Ok((record, replay))
    }
}

impl Replay {
    fn active(&self, phase: Phase) -> io::Result<&Frame> {
        match phase {
            Phase::Active => Ok(&self.report.after),
            Phase::Prepared if self.report.transfer.is_some() => self
                .report
                .before
                .as_ref()
                .ok_or_else(|| invalid("invalid_offer")),
            Phase::Prepared => Err(invalid("invalid_offer")),
        }
    }

    fn status(&self, phase: Phase) -> io::Result<Value> {
        let pending = (phase == Phase::Prepared).then(|| {
            let next = &self.report.after;
            json!({"writer":next.writer, "boundary":next.boundary, "world_tick":next.world_tick})
        });
        Ok(json!({"version":VERSION, "active":self.active(phase)?, "pending":pending}))
    }

    fn publish(&self, files: &Files, tape: WorldSave, phase: Phase) -> io::Result<Value> {
        let status = self.status(phase)?;
        let mut record = Record {
            version: VERSION,
            phase,
            writer: self.active(phase)?.writer.clone(),
            ownership: self.report.after.ownership.clone(),
            tape,
            digest: String::new(),
        };
        record.digest = record.checksum();
        let data = serde_json::to_vec(&record)?;
        if data.len() > LIMIT {
            return Err(invalid("input_limit"));
        }
        files.publish(NAME, &data)?;
        Ok(status)
    }
}

/// Adopt a verified prefix, including all transfers up to its final boundary.
pub fn create(dir: &Path, seed: WorldSave) -> io::Result<Value> {
    let replay = seed
        .regional_replay(seed.expedition().tick)
        .map_err(invalid)?;
    let files = Files::acquire(dir, true)?;
    replay.publish(&files, seed, Phase::Active)
}

pub fn inspect(dir: &Path) -> io::Result<Value> {
    let files = Files::acquire(dir, false)?;
    let (record, replay) = Record::read(&files)?;
    replay.status(record.phase)
}

fn check_extension(current: &WorldSave, tape: &WorldSave, until: u32) -> io::Result<()> {
    let prefix = current.expedition();
    let other = tape.expedition();
    if until > other.tick {
        return Err(invalid("end_of_tape"));
    }
    let joined = tape.handoff(prefix.tick).map_err(invalid)?;
    if joined.after.tip != current.digest() {
        if other.mission == prefix.mission {
            for t in 0..prefix.tick {
                let left = prefix.at(t).map_err(invalid)?;
                let right = other.at(t).map_err(invalid)?;
                if let Some(slot) = (0..4).find(|&i| left[i] != right[i]) {
                    return Err(invalid(format!("prefix_conflict input={t} slot={slot}")));
                }
            }
        }
        return Err(invalid("different_world"));
    }
    Ok(())
}

/// Admit up to the requested boundary, stopping on the first proposed transfer.
/// A delayed recipient cannot cause another input to run on either side.
pub fn advance(
    dir: &Path,
    writer: &str,
    tip: &str,
    until: u32,
    tape: Option<&WorldSave>,
) -> io::Result<Value> {
    let files = Files::acquire(dir, false)?;
    let (record, mut replay) = Record::read(&files)?;
    if record.phase == Phase::Prepared {
        return Err(invalid("handoff_pending"));
    }
    let active = &replay.report.after;
    if writer != active.writer || tip != active.tip {
        return Err(invalid("stale_writer"));
    }
    let world = &mut replay.world;
    if until <= active.boundary || until > world.game().mission().ticks {
        return Err(invalid("invalid_boundary"));
    }
    if world.game().finished() {
        return Err(invalid("expedition_ended"));
    }
    if let Some(tape) = tape {
        check_extension(&record.tape, tape, until)?;
    }
    let mut phase = Phase::Active;
    while world.game().state().tick < until && !world.game().finished() {
        let commands = match tape {
            Some(tape) => tape
                .expedition()
                .at(world.game().state().tick)
                .map_err(invalid)?,
            None => world.game().scripted(),
        };
        world.step(commands).map_err(invalid)?;
        if region(world) != active.region {
            phase = Phase::Prepared;
            break;
        }
    }
    let next = world.save().map_err(invalid)?;
    let checked = next
        .regional_replay(next.expedition().tick)
        .map_err(invalid)?;
    if checked.active(phase)?.writer != writer {
        return Err(invalid("skipped_transfer"));
    }
    checked.publish(&files, next, phase)
}

/// Validate the destination's receipt under the same lock as the publication.
/// Reconstruct old receipts from the confirmed prefix even after a return trip.
pub fn commit(dir: &Path, writer: &str, boundary: u32, receipt: &str) -> io::Result<Receipt> {
    let files = Files::acquire(dir, false)?;
    let (record, replay) = Record::read(&files)?;
    let latest = replay.report.after.boundary;
    let transfer = if boundary == latest {
        replay.report.transfer.clone()
    } else {
        record.tape.handoff(boundary).map_err(invalid)?.transfer
    }
    .ok_or_else(|| invalid("no_transfer"))?;
    if transfer.writer != writer || transfer.receipt != receipt {
        return Err(invalid("wrong_receipt"));
    }
    if boundary == latest && record.phase == Phase::Prepared {
        replay.publish(&files, record.tape, Phase::Active)?;
    }
    Ok(transfer)
}

/// Export only the confirmed world, even during an interrupted transfer.
pub fn export(dir: &Path, path: &Path) -> io::Result<Value> {
    let files = Files::acquire(dir, false)?;
    let (record, replay) = Record::read(&files)?;
    let live = match record.phase {
        Phase::Active => &record.tape,
        Phase::Prepared => replay
            .previous
            .as_ref()
            .ok_or_else(|| invalid("invalid_offer"))?,
    };
    publication::export(&files, path, &serde_json::to_vec(live)?)?;
    replay.status(record.phase)
}

/// The destination independently replays this portable world checkpoint.
pub fn offer(dir: &Path, path: &Path) -> io::Result<Value> {
    let files = Files::acquire(dir, false)?;
    let (record, replay) = Record::read(&files)?;
    if record.phase != Phase::Prepared {
        return Err(invalid("no_offer"));
    }
    publication::export(&files, path, &serde_json::to_vec(&record.tape)?)?;
    replay.status(record.phase)
}
