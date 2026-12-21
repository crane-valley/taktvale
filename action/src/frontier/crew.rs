//! Trusted local parties. Every machine commits the same four commands.
mod guest;
mod host;
mod store;
#[cfg(test)]
mod tests;
use super::{Commands, Game, Input, Journal, MAX_TICKS, Mission, Save};
use crate::party::{
    LOBBY_BUDGET, TIMEOUT, TURN_BUDGET, address, configure, invalid, read_before, take,
};
pub use guest::Guest;
pub use host::Host;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const MAGIC: &[u8; 4] = b"TVF1";
const HELLO: usize = 73;
const ACCEPT: usize = 41;
const READY: u8 = 1;
const REFUSED: u8 = 2;
const SETTLE: Duration = Duration::from_millis(MAX_TICKS as u64);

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

pub fn submission(binding: u32, tick: u32, input: Input) -> io::Result<[u8; 9]> {
    let mut bytes = [0; 9];
    bytes[..4].copy_from_slice(&binding.to_le_bytes());
    bytes[4..8].copy_from_slice(&tick.to_le_bytes());
    bytes[8] = input.code().map_err(invalid)?;
    Ok(bytes)
}
pub fn admit(binding: u32, tick: u32, bytes: [u8; 9]) -> io::Result<Input> {
    if bytes[..4] != binding.to_le_bytes() || bytes[4..8] != tick.to_le_bytes() {
        return Err(invalid("Stale expedition binding or turn"));
    }
    Input::unpack(bytes[8]).map_err(invalid)
}

pub struct Log {
    journal: Journal,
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
        let save = journal.save();
        let id = Sha256::digest(serde_json::to_vec(&save.mission)?).into();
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
    pub fn save(&self) -> Save {
        self.journal.save()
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
    fn hello(&self, slot: u8) -> [u8; HELLO] {
        let mut bytes = [0; HELLO];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4] = slot;
        bytes[5..37].copy_from_slice(&self.id);
        bytes[37..41].copy_from_slice(&self.boundary().to_le_bytes());
        bytes[41..].copy_from_slice(&self.prefix(self.boundary()).unwrap());
        bytes
    }
    fn commit(&mut self, turn: Turn) -> io::Result<[u8; 4]> {
        self.ready()?;
        let bytes = turn.encode()?;
        self.journal.step(turn.commands).map_err(invalid)?;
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
            self.journal = prior;
            return Err(error);
        }
        Ok(bytes)
    }
    pub fn checkpoint(&self) -> bool {
        self.done() || self.boundary().is_multiple_of(60)
    }
    pub fn stamp(&self) -> [u8; 32] {
        stamp(self.game())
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
