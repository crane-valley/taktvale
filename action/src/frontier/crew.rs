//! Trusted local parties. Every machine commits the same four commands.
mod guest;
mod host;
mod recording;
mod store;
#[cfg(test)]
mod tests;
use super::{Commands, Game, Input, Journal, MAX_TICKS, Mission, Save};
use crate::binary::{self, Reader};
use crate::frames::ExpeditionSubmissionV1 as Submission;
use crate::party::{
    LOBBY_BUDGET, TIMEOUT, TURN_BUDGET, address, configure, invalid, read_before, take,
};
pub use guest::Guest;
pub use host::Host;
use recording::Timeline;
pub use recording::{Placement, Recording};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const MAGIC: &[u8; 4] = b"TVF1";
// Only an authenticated room can opt in. One request remains on the wire
// for each tick, but the input sampled now is committed five turns later.
const BUFFERED: &[u8; 4] = b"TVQ1";
const LEAD: u32 = 5;
const GUIDED: u8 = u8::MAX;
// Room-only replies mark a scheduled boundary or a pause without another tick.
const LAST: u32 = 1 << 31;
const PAUSED: u32 = u32::MAX;
const HELLO: usize = 73;
const ACCEPT: usize = 41;
const READY: u8 = 1;
const REFUSED: u8 = 2;
const ROOM: u8 = 3;
const SETTLE: Duration = Duration::from_millis(MAX_TICKS as u64);
pub(crate) const FIRST_REPLY: Duration = LOBBY_BUDGET
    .saturating_add(SETTLE)
    .saturating_add(TIMEOUT.saturating_mul(2));

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Traffic {
    pub joined: u32,
    pub rejected: u32,
    pub lost: u32,
    pub received: u64,
    pub sent: u64,
    pub catchup: u64,
    pub receipts: u32,
    pub fallback: [u32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub commands: Commands,
    pub players: u8,
}
impl Turn {
    pub fn encode(self) -> io::Result<[u8; 4]> {
        if self.players > 15 {
            return Err(invalid("Unknown seat"));
        }
        let mut packed = u32::from(self.players) << 24;
        for (i, c) in self.commands.into_iter().enumerate() {
            packed |= u32::from(c.code().map_err(invalid)?) << (6 * i);
        }
        Ok(packed.to_le_bytes())
    }
    pub fn decode(bytes: [u8; 4]) -> io::Result<Self> {
        if bytes[3] > 15 {
            return Err(invalid("Reserved turn bits"));
        }
        let packed = u32::from_le_bytes(bytes);
        let mut commands = Commands::default();
        for (i, c) in commands.iter_mut().enumerate() {
            *c = Input::unpack(((packed >> (i * 6)) & 63) as u8).map_err(invalid)?;
        }
        Ok(Self {
            commands,
            players: bytes[3],
        })
    }
}

const SUBMISSION: usize = Submission::BYTES;

pub fn submission(binding: u32, tick: u32, input: Input) -> io::Result<[u8; SUBMISSION]> {
    Submission {
        binding,
        tick,
        code: input.code().map_err(invalid)?,
    }
    .encode()
    .map_err(Into::into)
}

pub fn admit(binding: u32, tick: u32, bytes: [u8; SUBMISSION]) -> io::Result<Input> {
    admit_submission(binding, tick, bytes, None)
}

fn admit_submission(
    binding: u32,
    tick: u32,
    bytes: [u8; SUBMISSION],
    guide: Option<Input>,
) -> io::Result<Input> {
    let frame = Submission::decode(&bytes).map_err(|_| invalid("Invalid expedition submission"))?;
    if frame.binding != binding || frame.tick != tick {
        return Err(invalid("Stale expedition binding or turn"));
    }
    let code = match (frame.code, guide) {
        (GUIDED, Some(input)) => input.code().map_err(invalid)?,
        (code, _) => code,
    };
    Input::unpack(code).map_err(invalid)
}

pub struct Log {
    journal: Timeline,
    id: [u8; 32],
    rows: Vec<[u8; 4]>,
    disk: Option<store::Writer>,
}
impl Log {
    pub fn new(mission: Mission) -> io::Result<Self> {
        Self::from_journal(Journal::new(mission).map_err(invalid)?)
    }
    pub fn restore(save: &Save) -> io::Result<Self> {
        Self::from_journal(save.verify().map_err(invalid)?)
    }
    fn from_journal(journal: Journal) -> io::Result<Self> {
        Self::from_timeline(Timeline::Local(journal))
    }
    fn from_timeline(journal: Timeline) -> io::Result<Self> {
        let save = journal.local().save();
        let local = Sha256::digest(serde_json::to_vec(&save.mission)?).into();
        let id = journal.placement().map_or(local, |p| p.mission(local));
        let mut rows = Vec::with_capacity(save.mission.ticks as usize);
        for tick in 0..save.tick {
            rows.push(
                Turn {
                    commands: save.at(tick).map_err(invalid)?,
                    players: 0,
                }
                .encode()?,
            );
        }
        Ok(Self {
            journal,
            id,
            rows,
            disk: None,
        })
    }
    pub fn game(&self) -> &Game {
        self.journal.game()
    }
    /// Local projection for existing simulation clients. Persist with recording().
    pub fn save(&self) -> Save {
        self.journal.local().save()
    }
    pub fn recording(&self) -> io::Result<Recording> {
        self.ready()?;
        self.journal.recording()
    }
    pub fn world(&self) -> Option<&super::world::WorldJournal> {
        self.journal.world()
    }
    pub fn placement(&self) -> Option<Placement> {
        self.journal.placement()
    }
    fn require_turn(&self) -> io::Result<()> {
        self.ready()?;
        if self.world().is_some_and(|w| w.world_tick().0 == u64::MAX) {
            return Err(invalid("world_tick_overflow"));
        }
        Ok(())
    }
    pub fn boundary(&self) -> u32 {
        self.game().state().tick
    }
    pub fn done(&self) -> bool {
        self.game().finished()
    }
    pub fn turn(&self, tick: u32) -> io::Result<Turn> {
        Turn::decode(
            *self
                .rows
                .get(tick as usize)
                .ok_or_else(|| invalid("Missing expedition turn"))?,
        )
    }
    fn prefix(&self, t: u32) -> Option<[u8; 32]> {
        let mut hash = Sha256::new();
        // Connection history is transient. A save retains only the admitted commands.
        for row in self.rows.get(..t as usize)? {
            hash.update(&row[..3]);
        }
        Some(hash.finalize().into())
    }
    fn hello(&self, slot: u8, buffered: bool) -> io::Result<[u8; HELLO]> {
        let tick = self.boundary();
        let prefix = self
            .prefix(tick)
            .ok_or_else(|| invalid("Missing expedition history"))?;
        binary::fixed(|out| {
            out.put(if buffered { BUFFERED } else { MAGIC })?;
            out.byte(slot)?;
            out.put(&self.id)?;
            out.u32(tick)?;
            out.put(&prefix)
        })
        .map_err(Into::into)
    }
    fn commit(&mut self, turn: Turn) -> io::Result<[u8; 4]> {
        self.ready()?;
        let bytes = turn.encode()?;
        self.journal.step(turn.commands)?;
        self.rows.push(bytes);
        if let Some(disk) = &mut self.disk
            && let Err(error) = disk.publish(self.journal.game(), &self.rows)
        {
            // A failed publication may already be visible. Reopen to resolve it.
            self.rows.pop();
            let mut prior = Journal::new(self.game().mission().clone()).map_err(invalid)?;
            for &row in &self.rows {
                prior.step(Turn::decode(row)?.commands).map_err(invalid)?;
            }
            self.journal = Timeline::at(prior, self.placement())?;
            return Err(error);
        }
        Ok(bytes)
    }
    pub fn checkpoint(&self) -> bool {
        self.done() || self.boundary().is_multiple_of(60)
    }
    pub fn stamp(&self) -> [u8; 32] {
        self.placement()
            .map_or_else(|| stamp(self.game()), |p| p.stamp(self.game()))
    }
}

pub fn stamp(game: &Game) -> [u8; 32] {
    let mut state = Sha256::new();
    state.update(b"taktvale-frontier-sync-1");
    state.update(game.state().tick.to_le_bytes());
    state.update(game.trace());
    state.update(game.digest());
    state.finalize().into()
}
