//! Carry the new table and just the ranges missing from a verified base.
//! Offsets may change. A matching size and digest identify reusable bytes.
use super::{MAX_BOOK, Range, Reader, Result, index, open};
use crate::record::hash_bytes;

pub const FORMAT: &str = "TVBDLT01";
pub const MAX_PATCH: usize = MAX_BOOK + 72;

fn find<'a>(old: &'a [Range], row: &Range) -> Option<&'a Range> {
    old.iter()
        .find(|v| v.size == row.size && v.hash == row.hash)
}

pub fn diff(base: &[u8], from: &str, next: &[u8], to: &str) -> Result<Vec<u8>> {
    let old = open(base, from)?.ranges;
    let target = open(next, to)?.ranges;
    let mut bytes = FORMAT.as_bytes().to_vec();
    bytes.extend(hash_bytes(from)?);
    bytes.extend(hash_bytes(to)?);
    bytes.extend(&next[..target[0].offset]);
    for row in target {
        if find(&old, &row).is_none() {
            bytes.extend(row.slice(next)?);
        }
    }
    Ok(bytes)
}

/// Both identities come from the caller. The patch cannot select its target.
pub fn apply(base: &[u8], from: &str, bytes: &[u8], to: &str) -> Result<Vec<u8>> {
    if bytes.len() > MAX_PATCH {
        return Err("patch_limit");
    }
    let mut r = Reader(bytes);
    if r.take(8)? != FORMAT.as_bytes() {
        return Err("patch_version");
    }
    if r.array()? != hash_bytes(from)? || r.array()? != hash_bytes(to)? {
        return Err("patch_identity");
    }
    let old = open(base, from)?.ranges;
    let table = r.0;
    let rows = index::read(&mut r)?;
    let mut next = table[..rows[0].offset].to_vec();
    for row in &rows {
        if let Some(cached) = find(&old, row) {
            next.extend(cached.slice(base)?);
        } else {
            next.extend(r.take(row.size)?);
        }
    }
    if !r.0.is_empty() {
        return Err("patch_trailing");
    }
    open(&next, to)?;
    Ok(next)
}
