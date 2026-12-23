use super::Result;
use blake3::Hash;
use std::io::{Read, Seek, SeekFrom};

pub const FORMAT: &str = "TVENCT01";
const _: () = assert!(FORMAT.len() == 8);
const PREFIX: usize = 16;
const ENTRY: usize = 48;
pub(crate) const TABLES: usize = 7;
pub const INDEX_BYTES: usize = PREFIX + TABLES * ENTRY;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(u16)]
pub enum Table {
    Encounter = 1,
    Moves = 2,
    Phases = 3,
    Weapons = 4,
    Path = 5,
    Overrides = 6,
    Offline = 7,
}

impl Table {
    pub fn name(self) -> &'static str {
        match self {
            Self::Encounter => "encounter",
            Self::Moves => "moves",
            Self::Phases => "phases",
            Self::Weapons => "weapons",
            Self::Path => "path",
            Self::Overrides => "overrides",
            Self::Offline => "offline",
        }
    }
}

struct Layout(Table, u16, usize, usize);
const LAYOUT: [Layout; TABLES] = [
    Layout(Table::Encounter, 16, 1, 1),
    Layout(Table::Moves, 16, 1, 8),
    Layout(Table::Phases, 24, 0, 5),
    Layout(Table::Weapons, 16, 2, 2),
    Layout(Table::Path, 8, 2, 128),
    Layout(Table::Overrides, 12, 0, 256),
    Layout(Table::Offline, 12, 0, 256),
];

pub const MAX_BINARY: usize = {
    let mut bytes = INDEX_BYTES;
    let mut i = 0;
    while i < TABLES {
        bytes += LAYOUT[i].1 as usize * LAYOUT[i].3;
        i += 1;
    }
    bytes
};

#[derive(Debug)]
pub struct Range {
    pub table: Table,
    pub count: usize,
    pub stride: usize,
    pub offset: usize,
    pub digest: Hash,
    bytes: usize,
}

impl Range {
    pub fn len(&self) -> usize {
        self.bytes
    }
    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }
    pub fn end(&self) -> usize {
        self.offset + self.bytes
    }

    pub(crate) fn verify(&self, bytes: &[u8]) -> Result<()> {
        if bytes.len() != self.bytes || blake3::hash(bytes) != self.digest {
            return Err("range_digest");
        }
        Ok(())
    }

    pub(crate) fn fetch<R: Read + Seek>(&self, reader: &mut R, bytes: &mut [u8]) -> Result<()> {
        reader
            .seek(SeekFrom::Start(self.offset as u64))
            .map_err(|_| "range_seek")?;
        reader.read_exact(bytes).map_err(|_| "range_read")?;
        self.verify(bytes)
    }
}

#[derive(Debug)]
pub struct Index {
    ranges: Vec<Range>,
    total: usize,
}

impl Index {
    /// Parse exactly the fixed index. All offsets are relative to the file start.
    pub fn read(bytes: &[u8], expected: Hash) -> Result<Self> {
        if bytes.len() != INDEX_BYTES || blake3::hash(bytes) != expected {
            return Err("index_digest");
        }
        if &bytes[..8] != FORMAT.as_bytes()
            || word(bytes, 12) != TABLES as u16
            || word(bytes, 14) != 0
        {
            return Err("index_version");
        }
        let mut cursor = INDEX_BYTES;
        let mut ranges = Vec::with_capacity(TABLES);
        for (entry, Layout(table, stride, min, max)) in
            bytes[PREFIX..].as_chunks::<ENTRY>().0.iter().zip(LAYOUT)
        {
            let count = number(entry, 4) as usize;
            let offset = number(entry, 8) as usize;
            let len = number(entry, 12) as usize;
            if word(entry, 0) != table as u16
                || word(entry, 2) != stride
                || !(min..=max).contains(&count)
                || offset != cursor
                || count.checked_mul(usize::from(stride)) != Some(len)
            {
                return Err("index_layout");
            }
            cursor = cursor.checked_add(len).ok_or("index_size")?;
            ranges.push(Range {
                table,
                count,
                stride: usize::from(stride),
                offset,
                digest: Hash::from_bytes(entry[16..].try_into().unwrap()),
                bytes: len,
            });
        }
        if number(bytes, 8) as usize != cursor {
            return Err("index_size");
        }
        Ok(Self {
            ranges,
            total: cursor,
        })
    }

    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }
    pub fn size(&self) -> usize {
        self.total
    }
}

pub(crate) fn word(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}
pub(crate) fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

pub(crate) fn pack(
    mut append: impl FnMut(usize, Table, &mut Vec<u8>) -> Result<()>,
) -> Result<Vec<u8>> {
    let mut out = vec![0; INDEX_BYTES];
    out[..8].copy_from_slice(FORMAT.as_bytes());
    out[12..14].copy_from_slice(&(TABLES as u16).to_le_bytes());
    for (i, Layout(table, stride, _, _)) in LAYOUT.into_iter().enumerate() {
        let start = PREFIX + i * ENTRY;
        let offset = u32::try_from(out.len()).map_err(|_| "index_size")?;
        append(i, table, &mut out)?;
        let data = &out[offset as usize..];
        let digest = blake3::hash(data);
        let len = u32::try_from(data.len()).map_err(|_| "index_size")?;
        let count = len / u32::from(stride);
        let entry = &mut out[start..start + ENTRY];
        entry[..2].copy_from_slice(&(table as u16).to_le_bytes());
        entry[2..4].copy_from_slice(&stride.to_le_bytes());
        entry[4..8].copy_from_slice(&count.to_le_bytes());
        entry[8..12].copy_from_slice(&offset.to_le_bytes());
        entry[12..16].copy_from_slice(&len.to_le_bytes());
        entry[16..].copy_from_slice(digest.as_bytes());
    }
    let total = u32::try_from(out.len()).map_err(|_| "index_size")?;
    out[8..12].copy_from_slice(&total.to_le_bytes());
    Ok(out)
}
