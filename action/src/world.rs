//! Single-writer crash recovery for a private, host-owned local directory.
//! All writers must use this API. External modification during play is unsupported.
use crate::{
    Arena, Frame, SAVE_BYTES,
    session::{Delivery, Receipt, Record, Session},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

mod ring;
use ring::Ring;

const SLOTS: [&str; 3] = ["a.save", "b.save", "c.save"];
const MAX: usize = 8 + SAVE_BYTES + 32;
const STAGING: &str = "pending.tmp";
const EPOCH: &str = "session.id";

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn encode(magic: &[u8; 4], epoch: u32, payload: &[u8]) -> Vec<u8> {
    let mut buf = magic.to_vec();
    buf.extend(epoch.to_le_bytes());
    buf.extend(payload);
    let sum = Sha256::digest(&buf);
    buf.extend(sum);
    buf
}

fn regular(path: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if !metadata.is_file() {
        return Err(invalid("Expected a regular world file"));
    }
    Ok(true)
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn checked(bytes: &[u8], tag: &[u8; 4], size: usize) -> io::Result<Option<u32>> {
    if bytes.len() >= 4 && &bytes[..4] != tag {
        return Err(invalid("Incompatible world version"));
    }
    if bytes.len() != size + 40 || Sha256::digest(&bytes[..8 + size])[..] != bytes[8 + size..] {
        return Ok(None);
    }
    let id = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if id == 0 {
        return Err(invalid("Invalid session generation"));
    }
    Ok(Some(id))
}

#[cfg(unix)]
fn flush_directory(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}
#[cfg(not(unix))]
fn flush_directory(_: &Path) -> io::Result<()> {
    Ok(())
}

struct Store {
    dir: PathBuf,
    lock: File,
}

impl Drop for Store {
    fn drop(&mut self) {
        // A concurrent process launch can temporarily retain a duplicate
        // descriptor. Closing this handle alone may leave the lock held.
        let _ = self.lock.unlock();
    }
}

impl Store {
    fn lock(dir: &Path) -> io::Result<Self> {
        let dir = dir.canonicalize()?;
        let path = dir.join("writer.lock");
        regular(&path)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        lock.try_lock().map_err(io::Error::from)?;
        Ok(Self { dir, lock })
    }

    fn publish(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let target = self.dir.join(name);
        regular(&target)?;
        let stage = self.dir.join(STAGING);
        if regular(&stage)? {
            fs::remove_file(&stage)?;
        }
        let mut file = File::create_new(&stage)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let mut written = Vec::new();
        File::open(&stage)?
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut written)?;
        if written != bytes {
            return Err(invalid("World write verification failed"));
        }
        fs::rename(&stage, target)?;
        flush_directory(&self.dir)
    }
}

// Prefer repairing a damaged file before using an intact placeholder.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Slot {
    Damaged,
    Empty,
    Saved(u32),
}

/// One full checkpoint per committed step, so recovery has no log tail.
/// A failed publish ends the session. Reopen to resolve ambiguous failures.
pub struct World {
    ring: Option<Ring>,
    store: Store,
    session: Session,
    epoch: u32,
    slots: [Slot; 3],
    damaged: usize,
    stopped: bool,
}

impl World {
    /// Create a new directory. Never initialize an existing world implicitly.
    pub fn create(dir: &Path, arena: Arena) -> io::Result<Self> {
        Self::initialize(dir, arena, false)
    }

    /// Opt in to a fixed-size checkpoint ring for new worlds only.
    pub fn create_ring(dir: &Path, arena: Arena) -> io::Result<Self> {
        Self::initialize(dir, arena, true)
    }

    fn initialize(dir: &Path, arena: Arena, use_ring: bool) -> io::Result<Self> {
        fs::create_dir(dir)?;
        let store = Store::lock(dir)?;
        let ring = if use_ring {
            let ring = Ring::create(&store, arena)?;
            store.publish(EPOCH, &encode(b"TVE2", 1, &[]))?;
            Some(ring)
        } else {
            store.publish(EPOCH, &encode(b"TVE1", 1, &[]))?;
            for name in &SLOTS[1..] {
                store.publish(name, &encode(b"TVP1", 1, &[]))?;
            }
            store.publish(SLOTS[0], &encode(b"TVW1", 1, &arena.save()))?;
            None
        };
        #[cfg(unix)]
        if let Some(parent) = store.dir.parent() {
            flush_directory(parent)?;
        }
        Ok(Self {
            ring,
            store,
            session: Session::new(1, arena),
            epoch: 1,
            slots: [Slot::Saved(arena.tick()), Slot::Empty, Slot::Empty],
            damaged: 0,
            stopped: false,
        })
    }

    /// Reserve a new session ID before admitting inputs, even on fallback.
    /// Unknown versions and storage errors always fail closed.
    pub fn resume(dir: &Path, allow_recovery: bool) -> io::Result<Self> {
        if !regular(&dir.join(EPOCH))? {
            return Err(invalid("Missing session generation"));
        }
        let store = Store::lock(dir)?;
        let counter = store.dir.join(EPOCH);
        if !regular(&counter)? {
            return Err(invalid("Missing session generation"));
        }
        let header = read(&counter)?;
        let tag = if header.starts_with(b"TVE2") {
            b"TVE2"
        } else {
            b"TVE1"
        };
        let last =
            checked(&header, tag, 0)?.ok_or_else(|| invalid("Damaged session generation"))?;
        let epoch = last
            .checked_add(1)
            .ok_or_else(|| invalid("Session generation exhausted"))?;
        let mut ring = if tag == b"TVE2" {
            for name in SLOTS {
                if regular(&store.dir.join(name))? {
                    return Err(invalid("Mixed checkpoint formats"));
                }
            }
            Some(Ring::open(&store)?)
        } else {
            if regular(&store.dir.join(ring::NAME))? {
                return Err(invalid("Mixed checkpoint formats"));
            }
            None
        };
        let mut slots = [Slot::Damaged; 3];
        let mut newest: Option<Arena> = None;
        let mut damaged = 0;
        for (index, name) in SLOTS.iter().enumerate() {
            let bytes = if let Some(ring) = &mut ring {
                ring.read(index)?
            } else {
                let path = store.dir.join(name);
                if !regular(&path)? {
                    damaged += 1;
                    continue;
                }
                read(&path)?
            };
            if bytes.starts_with(b"TVP1") {
                match checked(&bytes, b"TVP1", 0)? {
                    Some(1) => slots[index] = Slot::Empty,
                    Some(_) => return Err(invalid("Invalid placeholder generation")),
                    None => damaged += 1,
                }
                continue;
            }
            let Some(id) = checked(&bytes, b"TVW1", SAVE_BYTES)? else {
                damaged += 1;
                continue;
            };
            if id > last {
                return Err(invalid("Inconsistent session generation"));
            }
            let arena = Arena::load(&bytes[8..8 + SAVE_BYTES])
                .map_err(|_| invalid("Invalid world state"))?;
            if slots.contains(&Slot::Saved(arena.tick())) {
                return Err(invalid("Duplicate checkpoint boundary"));
            }
            slots[index] = Slot::Saved(arena.tick());
            if newest.is_none_or(|a| arena.tick() > a.tick()) {
                newest = Some(arena);
            }
        }
        let arena = newest.ok_or_else(|| invalid("No valid checkpoint"))?;
        if damaged > 0 && !allow_recovery {
            return Err(invalid("Damaged checkpoint requires explicit recovery"));
        }
        store.publish(EPOCH, &encode(tag, epoch, &[]))?;
        Ok(Self {
            ring,
            store,
            epoch,
            session: Session::new(epoch, arena),
            slots,
            damaged,
            stopped: false,
        })
    }

    pub fn generation(&self) -> u32 {
        self.epoch
    }
    pub fn damaged_on_open(&self) -> usize {
        self.damaged
    }

    fn running(&self) -> io::Result<()> {
        if self.stopped {
            return Err(io::Error::other("Reopen the world after a failed step"));
        }
        Ok(())
    }
    pub fn snapshot(&self) -> io::Result<[u8; SAVE_BYTES]> {
        self.running()?;
        Ok(self.session.snapshot())
    }

    /// A queue receipt is provisional until advance succeeds.
    pub fn deliver(&mut self, delivery: Delivery) -> io::Result<Receipt> {
        self.running()?;
        Ok(self.session.deliver(delivery))
    }

    pub fn advance(&mut self) -> io::Result<(Frame, Vec<Record>)> {
        self.running()?;
        self.stopped = true;
        let result = self
            .session
            .advance()
            .map_err(|_| invalid("World step failed"))?;
        let slot = self
            .slots
            .iter()
            .enumerate()
            .min_by_key(|(_, t)| **t)
            .unwrap()
            .0;
        let bytes = encode(b"TVW1", self.epoch, &self.session.snapshot());
        if let Some(ring) = &mut self.ring {
            ring.write(slot, &bytes)?;
        } else {
            self.store.publish(SLOTS[slot], &bytes)?;
        }
        self.slots[slot] = Slot::Saved(self.session.boundary());
        self.stopped = false;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
