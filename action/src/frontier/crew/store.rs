//! A local, single-writer history. A single selector chooses the committed prefix.
use super::*;
use crate::{
    frontier::world::MAX_WORLD_SAVE,
    publication::{self, Files, Reader},
};
use std::{
    fs::File,
    io::{Seek, SeekFrom},
    path::Path,
};
mod project;
#[cfg(test)]
mod tests;

const BASE: &str = "start.json";
const TAPE: &str = "turns.tvf";
const FORMAT: &[u8; 8] = b"TVFORD02";
const MARK: [u8; 2] = [0x35, 0xca];
const BODY: usize = 8 + 32 + 4 + 32;
const HEAD: usize = BODY + 32;
const START: usize = 1 + 2 * HEAD;
fn offset(slot: usize) -> usize {
    1 + slot * HEAD
}
fn header(base: [u8; 32], game: &Game, slot: usize) -> [u8; HEAD] {
    let mut head = [0; HEAD];
    head[..8].copy_from_slice(FORMAT);
    head[8..40].copy_from_slice(&base);
    head[40..44].copy_from_slice(&game.state().tick.to_le_bytes());
    head[44..BODY].copy_from_slice(&stamp(game));
    let seal = Sha256::new()
        .chain_update([MARK[slot]])
        .chain_update(&head[..BODY])
        .finalize();
    head[BODY..].copy_from_slice(&seal);
    head
}

fn write_at(f: &mut File, at: usize, bytes: &[u8]) -> io::Result<()> {
    f.seek(SeekFrom::Start(at as u64))?;
    f.write_all(bytes)
}
fn verify_at(f: &mut File, at: usize, bytes: &[u8]) -> io::Result<()> {
    let mut buf = [0; 512];
    f.seek(SeekFrom::Start(at as u64))?;
    for part in bytes.chunks(buf.len()) {
        let got = &mut buf[..part.len()];
        f.read_exact(got)?;
        if got != part {
            return Err(invalid("Expedition readback mismatch"));
        }
    }
    Ok(())
}

enum Handle {
    Snapshot(Vec<u8>),
    Open(File),
}
pub(super) struct Writer {
    handle: Handle,
    files: Files,
    base: [u8; 32],
    first: usize,
    committed: usize,
    slot: usize,
    poisoned: bool,
}
impl Writer {
    pub(super) fn publish(&mut self, game: &Game, rows: &[[u8; 4]]) -> io::Result<()> {
        self.poisoned = true;
        if let Handle::Snapshot(data) = &self.handle {
            // Replace an existing inode once so a hard link cannot redirect subsequent writes.
            self.handle = Handle::Open(self.files.replace_open(TAPE, data)?);
        }
        let Handle::Open(f) = &mut self.handle else {
            unreachable!()
        };
        let slot = 1 - self.slot;
        let head = header(self.base, game, slot);
        let pos = START + 3 * (self.committed - self.first);
        let mut suffix = Vec::with_capacity(3 * (rows.len() - self.committed));
        for row in &rows[self.committed..] {
            suffix.extend_from_slice(&row[..3]);
        }
        #[cfg(test)]
        {
            write_at(f, pos, &suffix[..suffix.len() / 2])?;
            crate::publication::faults::point("turn", "partial")?;
        }
        write_at(f, pos, &suffix)?;
        #[cfg(test)]
        crate::publication::faults::point("turn", "rows")?;
        write_at(f, offset(slot), &head)?;
        f.sync_data()?;
        verify_at(f, pos, &suffix)?;
        verify_at(f, offset(slot), &head)?;
        #[cfg(test)]
        crate::publication::faults::point("turn", "verified")?;
        // Readers ignore the new suffix until the one-byte selection is visible.
        write_at(f, 0, &[MARK[slot]])?;
        #[cfg(test)]
        crate::publication::faults::point("turn", "selected")?;
        // Invalidate the old head before acknowledging so a damaged selector cannot rewind it.
        write_at(f, offset(self.slot), &[0])?;
        f.sync_data()?;
        verify_at(f, 0, &[MARK[slot]])?;
        verify_at(f, offset(self.slot), &[0])?;
        #[cfg(test)]
        crate::publication::faults::point("turn", "flushed")?;
        self.committed = rows.len();
        self.slot = slot;
        self.poisoned = false;
        Ok(())
    }
}

struct Tape {
    base: [u8; 32],
    first: usize,
    data: Vec<u8>,
    slot: usize,
}

impl Log {
    pub fn stored(&self) -> bool {
        self.disk.is_some()
    }
    pub(super) fn ready(&self) -> io::Result<()> {
        if self.disk.as_ref().is_some_and(|disk| disk.poisoned) {
            return Err(io::Error::other(
                "Discard the host and reopen the expedition",
            ));
        }
        Ok(())
    }
    /// Create a fresh directory at this verified boundary. Keep the lock while hosting.
    pub fn persist(mut self, root: &Path) -> io::Result<Self> {
        if self.stored() {
            return Err(invalid("Expedition already has a writer"));
        }
        let start = serde_json::to_vec(&self.recording()?)?;
        let files = Files::acquire(root, true)?;
        files.publish(BASE, &start)?;
        let first = self.rows.len();
        let base = Sha256::digest(&start).into();
        let mut data = vec![0; START + 3 * (self.game().mission().ticks as usize - first)];
        data[0] = MARK[0];
        data[1..=HEAD].copy_from_slice(&header(base, self.game(), 0));
        let handle = Handle::Open(files.replace_open(TAPE, &data)?);
        self.disk = Some(Writer {
            handle,
            files,
            base,
            first,
            committed: first,
            slot: 0,
            poisoned: false,
        });
        Ok(self)
    }
    /// Replay the last published prefix under the directory lock.
    pub fn open(root: &Path) -> io::Result<Self> {
        let files = Files::acquire(root, false)?;
        let (log, tape) = Self::read_tape(files.reader())?;
        Ok(log.attach(files, tape))
    }
    fn read_tape(files: &Reader) -> io::Result<(Self, Tape)> {
        let start = files.read(BASE, MAX_WORLD_SAVE as u64)?;
        let base = Sha256::digest(&start).into();
        let recording = Recording::read(&start)?;
        let mut log = recording.restore()?;
        let save = recording.local();
        let len = START + 3 * (save.mission.ticks - save.tick) as usize;
        let data = files.read(TAPE, len as u64)?;
        if data.len() != len {
            return Err(invalid("Invalid expedition tape length"));
        }
        let slot = MARK
            .iter()
            .position(|m| *m == data[0])
            .ok_or_else(|| invalid("Invalid expedition selector"))?;
        let head = &data[offset(slot)..offset(slot) + HEAD];
        let at = u32::from_le_bytes(head[40..44].try_into().unwrap());
        if at < save.tick || at > save.mission.ticks {
            return Err(invalid("Invalid expedition boundary"));
        }
        let end = START + 3 * (at - save.tick) as usize;
        for &[a, b, c] in data[START..end].as_chunks::<3>().0 {
            log.commit(Turn::decode([a, b, c, 0])?)?;
        }
        if header(base, log.game(), slot) != head {
            return Err(invalid("Expedition replay mismatch"));
        }
        Ok((
            log,
            Tape {
                base,
                first: save.tick as usize,
                data,
                slot,
            },
        ))
    }
    fn attach(mut self, files: Files, tape: Tape) -> Self {
        self.disk = Some(Writer {
            handle: Handle::Snapshot(tape.data),
            files,
            base: tape.base,
            first: tape.first,
            committed: self.boundary() as usize,
            slot: tape.slot,
            poisoned: false,
        });
        self
    }
    pub fn export(&self, path: &Path) -> io::Result<()> {
        self.ready()?;
        let disk = self
            .disk
            .as_ref()
            .ok_or_else(|| invalid("Expected a stored expedition"))?;
        publication::export(&disk.files, path, &serde_json::to_vec(&self.recording()?)?)
    }
    /// Extend by a complete verified recording. Publishing an identical prefix is a no-op.
    pub fn append(&mut self, save: &Save) -> io::Result<()> {
        self.ready()?;
        self.extend_with(Self::restore(save)?)
    }

    pub fn append_recording(&mut self, recording: &Recording) -> io::Result<()> {
        self.ready()?;
        self.extend_with(recording.restore()?)
    }

    fn extend_with(&mut self, next: Self) -> io::Result<()> {
        if next.id != self.id || next.prefix(self.boundary()) != self.prefix(self.boundary()) {
            return Err(invalid("Recording does not extend the expedition"));
        }
        self.install(next)
    }
    /// Test the scripted suffix before committing it as one publication.
    pub fn advance_to(&mut self, at: u32) -> io::Result<()> {
        self.ready()?;
        if at < self.boundary() || at > self.game().mission().ticks {
            return Err(invalid("Invalid expedition target"));
        }
        if at == self.boundary() {
            return Ok(());
        }
        let mut next = self.recording()?.verify()?;
        while next.game().state().tick < at {
            next.step(next.game().scripted())?;
        }
        self.install(Self::from_timeline(next)?)
    }
    fn install(&mut self, next: Self) -> io::Result<()> {
        let old = self.rows.len();
        if old == next.rows.len() {
            return Ok(());
        }
        if let Some(disk) = &mut self.disk {
            disk.publish(next.game(), &next.rows)?;
        }
        self.rows.extend_from_slice(&next.rows[old..]);
        self.journal = next.journal;
        Ok(())
    }
}
