//! A world is its start and every event since. A journal keeps, stores and replays both.
mod file;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    binary::{Reader, WriteResult, Writer},
    invalid,
    publication::{self, Files},
};
use file::Disk;
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, Read as _},
    path::Path,
    sync::OnceLock,
};

pub type Hash = [u8; 32];

pub const MAX_EVENT: usize = 64;
pub const MAX_START: usize = 256 * 1024;
pub const MAX_LOG: usize = 256 * 1024 * 1024;
const STRIDE: u64 = 4096;

/// The rules of one game, as a deterministic function of a start and events.
pub trait World: Sized {
    /// Names the game and the version of its start and events.
    const FORMAT: [u8; 8];
    /// Digest of the sources of the rules.
    const RULES: Hash;
    /// The most events between two states that a host proves to a peer that keeps up.
    const CHECK: u64;
    type Event: Copy + PartialEq;
    type Effect;

    /// Accepts only the canonical bytes of a valid start.
    fn start(bytes: &[u8]) -> io::Result<Self>;
    /// Writes 1 to [`MAX_EVENT`] bytes.
    fn write(event: Self::Event, out: &mut Writer<'_>) -> WriteResult<()>;
    /// Accepts only what [`World::write`] writes.
    fn read(bytes: &[u8]) -> io::Result<Self::Event>;
    /// Fails only for an event that no history may hold. The host then stops.
    fn apply(&mut self, event: Self::Event) -> io::Result<Self::Effect>;
    fn digest(&self) -> Hash;
}

/// A point in one history. The tip proves the game, the start and every event before it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    pub at: u64,
    pub tip: Hash,
}

pub fn hex(hash: &Hash) -> String {
    hash.iter().fold(String::with_capacity(64), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

#[derive(Clone, Copy)]
struct Mark {
    offset: usize,
    tip: Hash,
}

pub struct Journal<W> {
    world: W,
    start: Vec<u8>,
    events: Vec<u8>,
    position: Position,
    marks: Vec<Mark>,
    state: OnceLock<Hash>,
    disk: Option<Disk>,
    broken: bool,
}

fn event(log: &[u8]) -> io::Result<(&[u8], &[u8])> {
    let (&length, rest) = log
        .split_first()
        .ok_or_else(|| invalid("Truncated world event"))?;
    if !(1..=MAX_EVENT).contains(&length.into()) {
        return Err(invalid("Invalid length of a world event"));
    }
    rest.split_at_checked(length.into())
        .ok_or_else(|| invalid("Truncated world event"))
}

fn link(tip: Hash, bytes: &[u8]) -> Hash {
    Sha256::new()
        .chain_update(tip)
        .chain_update([bytes.len() as u8])
        .chain_update(bytes)
        .finalize()
        .into()
}

impl<W: World> Journal<W> {
    pub fn new(start: Vec<u8>) -> io::Result<Self> {
        if start.len() > MAX_START {
            return Err(invalid("World start too large"));
        }
        let world = W::start(&start)?;
        let tip = Sha256::digest(file::preamble::<W>(&start)).into();
        Ok(Self {
            world,
            start,
            events: vec![],
            position: Position { at: 0, tip },
            marks: vec![Mark { offset: 0, tip }],
            state: OnceLock::new(),
            disk: None,
            broken: false,
        })
    }

    pub fn world(&self) -> &W {
        &self.world
    }

    pub fn start(&self) -> &[u8] {
        &self.start
    }

    pub fn position(&self) -> Position {
        self.position
    }

    pub fn tip(&self) -> String {
        hex(&self.position.tip)
    }

    pub fn state(&self) -> Hash {
        *self.state.get_or_init(|| self.world.digest())
    }

    /// Proves the history and the state at the present position.
    pub fn stamp(&self) -> Hash {
        Sha256::new()
            .chain_update(b"taktvale stamp")
            .chain_update(self.position.tip)
            .chain_update(self.state())
            .finalize()
            .into()
    }

    pub fn stored(&self) -> bool {
        self.disk.is_some()
    }

    pub fn ready(&self) -> io::Result<()> {
        if self.broken {
            return Err(io::Error::other("Discard this world and open it again"));
        }
        Ok(())
    }

    fn step(&mut self, bytes: &[u8], event: W::Event) -> io::Result<W::Effect> {
        let effect = self.world.apply(event)?;
        self.events.push(bytes.len() as u8);
        self.events.extend_from_slice(bytes);
        self.position = Position {
            at: self.position.at + 1,
            tip: link(self.position.tip, bytes),
        };
        if self.position.at.is_multiple_of(STRIDE) {
            self.marks.push(Mark {
                offset: self.events.len(),
                tip: self.position.tip,
            });
        }
        Ok(effect)
    }

    fn change<T>(&mut self, act: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<T> {
        self.ready()?;
        self.broken = true;
        self.state = OnceLock::new();
        let result = act(self)?;
        self.broken = false;
        Ok(result)
    }

    fn room(&self, bytes: usize) -> io::Result<()> {
        if bytes > MAX_LOG - self.events.len() {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "The history of this world is full",
            ));
        }
        Ok(())
    }

    /// Applies and stores the events as one unit. After an error in between,
    /// only opening the world again tells whether they were stored.
    pub fn append(&mut self, events: &[W::Event]) -> io::Result<Vec<W::Effect>> {
        self.ready()?;
        let mut batch = Vec::with_capacity(events.len());
        for &event in events {
            let mut buffer = [0; MAX_EVENT];
            let mut out = Writer::new(&mut buffer);
            W::write(event, &mut out)?;
            let used = out.used();
            if used == 0 {
                return Err(invalid("Empty world event"));
            }
            batch.push((buffer, used, event));
        }
        self.room(batch.iter().map(|(_, used, _)| used + 1).sum())?;
        if batch.is_empty() {
            return Ok(vec![]);
        }
        self.change(|journal| {
            let effects = batch
                .into_iter()
                .map(|(buffer, used, event)| journal.step(&buffer[..used], event))
                .collect::<io::Result<_>>()?;
            journal.publish()?;
            Ok(effects)
        })
    }

    /// Appends events in the form of [`Journal::part`]. Shows each with the world
    /// after it, before any of them is stored.
    pub fn replay(
        &mut self,
        mut log: &[u8],
        mut see: impl FnMut(&W, W::Event, W::Effect),
    ) -> io::Result<()> {
        self.room(log.len())?;
        if log.is_empty() {
            return self.ready();
        }
        self.change(|journal| {
            while !log.is_empty() {
                let (bytes, rest) = event(log)?;
                let event = W::read(bytes)?;
                let effect = journal.step(bytes, event)?;
                see(&journal.world, event, effect);
                log = rest;
            }
            journal.publish()
        })
    }

    fn publish(&mut self) -> io::Result<()> {
        if let Some(mut disk) = self.disk.take() {
            disk.publish(self)?;
            self.disk = Some(disk);
        }
        Ok(())
    }

    pub fn history(&self) -> impl Iterator<Item = W::Event> + '_ {
        let mut log = &self.events[..];
        std::iter::from_fn(move || {
            let (bytes, rest) = event(log).ok()?;
            log = rest;
            W::read(bytes).ok()
        })
    }

    /// The place in the log where the events after `from` begin, if `from` lies in this history.
    pub fn since(&self, from: Position) -> Option<usize> {
        if from.at > self.position.at {
            return None;
        }
        let mark = self.marks[(from.at / STRIDE) as usize];
        let mut log = &self.events[mark.offset..];
        let mut tip = mark.tip;
        for _ in 0..from.at % STRIDE {
            let (bytes, rest) = event(log).ok()?;
            tip = link(tip, bytes);
            log = rest;
        }
        (tip == from.tip).then_some(self.events.len() - log.len())
    }

    /// At most `count` whole events from a place in the log, in at most `limit` bytes.
    pub fn part(&self, offset: usize, count: u64, limit: usize) -> (u64, &[u8]) {
        let log = &self.events[offset..];
        let mut rest = log;
        let mut taken = 0;
        while taken < count
            && let Ok((_, next)) = event(rest)
            && log.len() - next.len() <= limit
        {
            rest = next;
            taken += 1;
        }
        (taken, &log[..log.len() - rest.len()])
    }

    /// Whether the history of `other` begins with all of this one.
    pub fn leads_to(&self, other: &Self) -> bool {
        other.since(self.position).is_some()
    }

    /// Appends what a longer history of the same world has more.
    pub fn follow(&mut self, longer: &Self) -> io::Result<()> {
        let offset = longer
            .since(self.position)
            .ok_or_else(|| invalid("Expected a longer history of this world"))?;
        self.replay(&longer.events[offset..], |_, _, _| {})
    }

    pub fn copy(&self) -> io::Result<Self>
    where
        W: Clone,
    {
        self.ready()?;
        Ok(Self {
            world: self.world.clone(),
            start: self.start.clone(),
            events: self.events.clone(),
            position: self.position,
            marks: self.marks.clone(),
            state: self.state.clone(),
            disk: None,
            broken: false,
        })
    }

    /// Stores this world in a new directory.
    pub fn create(self, root: &Path) -> io::Result<Self> {
        self.ready()?;
        if self.stored() {
            return Err(invalid("This world is stored already"));
        }
        self.settle(Files::acquire(root, true)?)
    }

    /// Opens a stored world for one writer.
    pub fn open(root: &Path) -> io::Result<Self> {
        let files = Files::acquire(root, false)?;
        Self::load(files.reader())?.settle(files)
    }

    /// Reads a stored world that no writer holds.
    pub fn inspect(root: &Path) -> io::Result<Self> {
        Self::load(&publication::Reader::shared(root)?)
    }

    pub(crate) fn load(files: &publication::Reader) -> io::Result<Self> {
        Self::unpack(&files.read(file::NAME, file::LIMIT)?)
    }

    pub(crate) fn settle(mut self, files: Files) -> io::Result<Self> {
        self.disk = Some(Disk::write(files, &self)?);
        Ok(self)
    }

    /// Reads a file of [`Journal::export`].
    pub fn import(path: &Path) -> io::Result<Self> {
        let mut bytes = vec![];
        let file = File::open(path)?;
        file.take(file::LIMIT + 1).read_to_end(&mut bytes)?;
        Self::unpack(&bytes)
    }

    pub fn files(&self) -> Option<&Files> {
        self.disk.as_ref().map(Disk::files)
    }

    /// Writes the world as one file outside its directory. [`Journal::import`] reads it.
    pub fn export(&self, path: &Path) -> io::Result<()> {
        self.ready()?;
        let files = self
            .files()
            .ok_or_else(|| invalid("Expected a stored world"))?;
        publication::export(files, path, &self.pack())
    }
}

pub(crate) fn position(fields: &mut Reader<'_>) -> io::Result<Position> {
    Ok(Position {
        at: fields.u64()?,
        tip: fields.array()?,
    })
}
