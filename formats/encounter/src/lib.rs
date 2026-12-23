//! Portable encounter tables for the headless four-player simulation.
mod recipe;
mod wire;

use blake3::Hash;
use std::io::{Read, Seek, SeekFrom};
use taktvale_action::hunt::{Hunt, Script};
pub use wire::{FORMAT, INDEX_BYTES, Index, MAX_BINARY, Range, Table};

pub type Result<T> = std::result::Result<T, &'static str>;

/// Validate authoring input before resolving and narrowing any fields.
pub fn cook(source: &[u8]) -> Result<Vec<u8>> {
    let script = Script::read(source).map_err(|err| err.code())?;
    let bytes = wire::pack(|_, table, out| recipe::encode(&script, table, out))?;
    verify_product(&script, &bytes)?;
    Ok(bytes)
}

fn verify_product(script: &Script, bytes: &[u8]) -> Result<()> {
    let game = open(bytes, identity(bytes)?)?;
    if game.script() != script {
        return Err("cook_round_trip");
    }
    Ok(())
}

pub struct Recook {
    pub bytes: Vec<u8>,
    pub encoded: Vec<Table>,
    pub reused: Vec<Table>,
}

/// Reuse a verified table only if all inputs to its v1 encoding agree.
/// A moved table gets its new offset when the directory is written.
pub fn recook(source: &[u8], prior: &[u8], expected: Hash) -> Result<Recook> {
    let script = Script::read(source).map_err(|err| err.code())?;
    let old = open(prior, expected)?;
    let index = Index::read(&prior[..INDEX_BYTES], expected)?;
    let mut encoded = Vec::new();
    let mut reused = Vec::new();
    let bytes = wire::pack(|i, table, out| {
        if recipe::unchanged(table, old.script(), &script) {
            let record = &index.ranges()[i];
            out.extend_from_slice(&prior[record.offset..record.end()]);
            reused.push(table);
            Ok(())
        } else {
            encoded.push(table);
            recipe::encode(&script, table, out)
        }
    })?;
    verify_product(&script, &bytes)?;
    Ok(Recook {
        bytes,
        encoded,
        reused,
    })
}

/// For publishing freshly cooked output. Readers need a separately trusted ID.
pub fn identity(cooked: &[u8]) -> Result<Hash> {
    Ok(blake3::hash(
        cooked.get(..INDEX_BYTES).ok_or("short_index")?,
    ))
}

/// Check the index, every payload and the simulation invariants before use.
pub fn open(cooked: &[u8], expected: Hash) -> Result<Hunt> {
    let index = Index::read(cooked.get(..INDEX_BYTES).ok_or("short_index")?, expected)?;
    if cooked.len() != index.size() {
        return Err("file_size");
    }
    let mut tables = [&[][..]; wire::TABLES];
    for (slot, range) in tables.iter_mut().zip(index.ranges()) {
        let bytes = &cooked[range.offset..range.end()];
        range.verify(bytes)?;
        *slot = bytes;
    }
    let script = recipe::decode(tables)?;
    Hunt::new(script).map_err(|err| err.code())
}

fn read_index<R: Read + Seek>(input: &mut R, expected: Hash) -> Result<(Index, [u8; INDEX_BYTES])> {
    let mut bytes = [0; INDEX_BYTES];
    input.seek(SeekFrom::Start(0)).map_err(|_| "index_seek")?;
    input.read_exact(&mut bytes).map_err(|_| "index_read")?;
    let index = Index::read(&bytes, expected)?;
    if input.seek(SeekFrom::End(0)).map_err(|_| "file_seek")? != index.size() as u64 {
        return Err("file_size");
    }
    Ok((index, bytes))
}

pub struct Update {
    pub bytes: Vec<u8>,
    pub reused: Vec<Table>,
    pub fetched: Vec<Table>,
    pub old_read: usize,
    pub new_read: usize,
}

/// Only the two indices and one copy of each target table are read.
/// A corrupt selected range fails the update, leaving the old file untouched.
pub fn update<A: Read + Seek, B: Read + Seek>(
    old: &mut A,
    old_id: Hash,
    new: &mut B,
    new_id: Hash,
) -> Result<Update> {
    let (base, _) = read_index(old, old_id)?;
    let (target, header) = read_index(new, new_id)?;
    let mut result = Update {
        bytes: vec![0; target.size()],
        reused: vec![],
        fetched: vec![],
        old_read: INDEX_BYTES,
        new_read: INDEX_BYTES,
    };
    result.bytes[..INDEX_BYTES].copy_from_slice(&header);
    for (from, to) in base.ranges().iter().zip(target.ranges()) {
        if to.is_empty() {
            continue;
        }
        let destination = &mut result.bytes[to.offset..to.end()];
        if from.digest == to.digest && from.len() == to.len() {
            from.fetch(old, destination)?;
            result.reused.push(to.table);
            result.old_read += to.len();
        } else {
            to.fetch(new, destination)?;
            result.fetched.push(to.table);
            result.new_read += to.len();
        }
    }
    open(&result.bytes, new_id)?;
    Ok(result)
}
