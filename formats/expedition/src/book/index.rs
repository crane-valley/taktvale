//! The graph always occupies row zero. Template rows follow in first-use order.
use super::{FORMAT, MAX_BOOK, MAX_CHAPTERS, MAX_MANIFEST, MAX_PRODUCT, Reader, Result};
use crate::record::hash_bytes;

pub const HEADER: usize = 16;
pub const ROW: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub offset: usize,
    pub size: usize,
    pub hash: blake3::Hash,
}

impl Range {
    pub(super) fn slice<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8]> {
        bytes
            .get(self.offset..self.offset + self.size)
            .ok_or("book_range")
    }
}

pub(super) fn pack(rows: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut bytes = FORMAT.as_bytes().to_vec();
    bytes.extend(
        u32::try_from(rows.len())
            .map_err(|_| "book_count")?
            .to_le_bytes(),
    );
    bytes.extend([0; 4]);
    let mut offset = HEADER + ROW * rows.len();
    for data in rows {
        let num = |n: usize| u32::try_from(n).map_err(|_| "book_limit");
        bytes.extend(num(offset)?.to_le_bytes());
        bytes.extend(num(data.len())?.to_le_bytes());
        bytes.extend(blake3::hash(data).as_bytes());
        offset += data.len();
    }
    for data in rows {
        bytes.extend(data);
    }
    Ok(bytes)
}

pub(super) fn read(r: &mut Reader<'_>) -> Result<Vec<Range>> {
    if r.take(8)? != FORMAT.as_bytes() {
        return Err("book_version");
    }
    let count = r.number()? as usize;
    if !(2..=MAX_CHAPTERS + 1).contains(&count) || r.number()? != 0 {
        return Err("book_header");
    }
    let mut end = HEADER + ROW * count;
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        let offset = r.number()? as usize;
        let size = r.number()? as usize;
        let limit = if i == 0 { MAX_MANIFEST } else { MAX_PRODUCT };
        if offset != end || size == 0 || size > limit {
            return Err("book_range");
        }
        end += size;
        rows.push(Range {
            offset,
            size,
            hash: blake3::Hash::from_bytes(r.array()?),
        });
    }
    Ok(rows)
}

pub(super) fn verify(bytes: &[u8], expected: &str) -> Result<Vec<Range>> {
    if bytes.len() > MAX_BOOK {
        return Err("book_limit");
    }
    if hash_bytes(expected)? != *blake3::hash(bytes).as_bytes() {
        return Err("book_digest");
    }
    let mut r = Reader(bytes);
    let rows = read(&mut r)?;
    for row in &rows {
        if blake3::hash(r.take(row.size)?) != row.hash {
            return Err("range_digest");
        }
    }
    if !r.0.is_empty() {
        return Err("book_trailing");
    }
    Ok(rows)
}
