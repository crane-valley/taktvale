use super::{Hash, Journal, MAX_LOG, MAX_START, Position, World, position};
use crate::{
    binary::Reader,
    invalid,
    publication::{Files, faults},
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

pub const NAME: &str = "world.tvw";
const MAGIC: &[u8; 8] = b"TVWORLD1";
const PREFIX: usize = 8 + 8 + 4;
const BLOCK: usize = 4096;
const SLOT: usize = 2 * BLOCK;
const FIELDS: usize = 8 + 8 + 32 + 32 + 2;
const TAIL: usize = SLOT - FIELDS - 32;
pub const LIMIT: u64 =
    ((PREFIX + MAX_START + 32).next_multiple_of(BLOCK) + 2 * SLOT + MAX_LOG) as u64;

pub fn preamble<W: World>(start: &[u8]) -> Vec<u8> {
    [
        MAGIC,
        &W::FORMAT[..],
        &(start.len() as u32).to_le_bytes(),
        start,
    ]
    .concat()
}

struct Head {
    position: Position,
    length: u64,
    state: Hash,
    tail: Vec<u8>,
}

fn seal(slot: usize, root: Hash, body: &[u8]) -> Hash {
    Sha256::new()
        .chain_update([slot as u8])
        .chain_update(root)
        .chain_update(body)
        .finalize()
        .into()
}

fn head<W: World>(journal: &Journal<W>, slot: usize, blocks: usize) -> Vec<u8> {
    let tail = &journal.events[blocks..];
    let mut out = Vec::with_capacity(FIELDS + tail.len() + 32);
    out.extend(journal.position.at.to_le_bytes());
    out.extend(journal.position.tip);
    out.extend((journal.events.len() as u64).to_le_bytes());
    out.extend(journal.state());
    out.extend((tail.len() as u16).to_le_bytes());
    out.extend(tail);
    out.extend(seal(slot, journal.marks[0].tip, &out));
    out
}

fn read_head(slot: usize, root: Hash, bytes: &[u8]) -> io::Result<Head> {
    let mut fields = Reader::new(bytes);
    let position = position(&mut fields)?;
    let length = fields.u64()?;
    let state = fields.array()?;
    let tail = fields.u16()?.into();
    let tail = fields.take(tail)?.to_vec();
    if seal(slot, root, &bytes[..FIELDS + tail.len()]) != fields.array()? {
        return Err(invalid("Damaged world head"));
    }
    Ok(Head {
        position,
        length,
        state,
        tail,
    })
}

fn write_at(file: &mut File, at: usize, bytes: &[u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(at as u64))?;
    file.write_all(bytes)
}

fn verify_at(file: &mut File, at: usize, bytes: &[u8]) -> io::Result<()> {
    let mut found = [0; BLOCK];
    file.seek(SeekFrom::Start(at as u64))?;
    for part in bytes.chunks(BLOCK) {
        let found = &mut found[..part.len()];
        file.read_exact(found)?;
        if found != part {
            return Err(invalid("World readback mismatch"));
        }
    }
    Ok(())
}

pub struct Disk {
    files: Files,
    file: File,
    base: usize,
    slot: usize,
    blocks: usize,
}

impl Disk {
    pub fn files(&self) -> &Files {
        &self.files
    }

    pub fn write<W: World>(files: Files, journal: &Journal<W>) -> io::Result<Self> {
        let file = files.replace_open(NAME, &journal.pack())?;
        file.sync_all()?;
        Ok(Self {
            files,
            file,
            base: base(journal.start.len()),
            slot: 0,
            blocks: whole(journal.events.len()),
        })
    }

    pub fn publish<W: World>(&mut self, journal: &Journal<W>) -> io::Result<()> {
        let place = |slot| self.base + slot * SLOT;
        let first = place(2) + self.blocks;
        let mut blocks: &[u8] = &[];
        if journal.events.len() - self.blocks > TAIL {
            let end = whole(journal.events.len());
            blocks = &journal.events[self.blocks..end];
            write_at(&mut self.file, first, blocks)?;
            self.blocks = end;
        }
        faults::point("append", "blocks")?;
        let slot = 1 - self.slot;
        let head = head(journal, slot, self.blocks);
        faults::partial("append", || {
            write_at(&mut self.file, place(slot), &head[..head.len() / 2])
        })?;
        write_at(&mut self.file, place(slot), &head)?;
        faults::point("append", "head")?;
        self.file.sync_data()?;
        verify_at(&mut self.file, first, blocks)?;
        verify_at(&mut self.file, place(slot), &head)?;
        faults::point("append", "durable")?;
        // The append may only succeed once damage to the new head can no
        // longer bring back the old one.
        write_at(&mut self.file, place(self.slot), &[0; FIELDS])?;
        self.file.sync_data()?;
        verify_at(&mut self.file, place(self.slot), &[0; FIELDS])?;
        faults::point("append", "cleared")?;
        self.slot = slot;
        Ok(())
    }
}

fn whole(length: usize) -> usize {
    length / BLOCK * BLOCK
}

fn base(start: usize) -> usize {
    (PREFIX + start + 32).next_multiple_of(BLOCK)
}

impl<W: World> Journal<W> {
    /// The whole world as one file.
    pub fn pack(&self) -> Vec<u8> {
        let blocks = whole(self.events.len());
        let mut out = preamble::<W>(&self.start);
        out.extend(self.marks[0].tip);
        out.resize(base(self.start.len()), 0);
        let place = out.len();
        out.extend(head(self, 0, blocks));
        out.resize(place + 2 * SLOT, 0);
        out.extend(&self.events[..blocks]);
        out
    }

    /// Replays a world from [`Journal::pack`] and checks every byte that it names.
    pub fn unpack(bytes: &[u8]) -> io::Result<Self> {
        let mut fields = Reader::new(bytes);
        if &fields.array()? != MAGIC {
            return Err(invalid("Expected a Taktvale world"));
        }
        if fields.array()? != W::FORMAT {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "This world belongs to another game or version",
            ));
        }
        let length = fields.u32()? as usize;
        if length > MAX_START {
            return Err(invalid("World start too large"));
        }
        let start = fields.take(length)?;
        let root = fields.array()?;
        if Sha256::digest(&bytes[..PREFIX + length])[..] != root {
            return Err(invalid("Damaged world start"));
        }
        let base = base(length);
        let blocks = bytes
            .get(base + 2 * SLOT..)
            .ok_or_else(|| invalid("Truncated world"))?;
        let mut heads: Vec<_> = (0..2)
            .filter_map(|slot| read_head(slot, root, &bytes[base + slot * SLOT..][..SLOT]).ok())
            .collect();
        heads.sort_by_key(|head| std::cmp::Reverse(head.position.at));
        let mut result = Err(invalid("No complete world head"));
        for head in heads {
            result = Self::rebuild(start, blocks, head);
            if result.is_ok() {
                break;
            }
        }
        result
    }

    fn rebuild(start: &[u8], blocks: &[u8], head: Head) -> io::Result<Self> {
        let mismatch = || invalid("World replay mismatch");
        let length = usize::try_from(head.length).map_err(|_| mismatch())?;
        let stored = length.checked_sub(head.tail.len()).ok_or_else(mismatch)?;
        if length > MAX_LOG || !stored.is_multiple_of(BLOCK) {
            return Err(mismatch());
        }
        let blocks = blocks.get(..stored).ok_or_else(mismatch)?;
        let mut journal = Self::new(start.to_vec())?;
        journal.replay(&[blocks, &head.tail].concat(), |_, _, _| {})?;
        if journal.position != head.position || journal.state() != head.state {
            return Err(mismatch());
        }
        Ok(journal)
    }
}
