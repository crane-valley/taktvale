//! Checked little-endian fields for the fixed records and their enclosing messages.
//! Domain checks (seats, clocks, legal commands) belong to the protocol adapters.
use std::io;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Bounds;

impl From<Bounds> for io::Error {
    fn from(_: Bounds) -> Self {
        io::ErrorKind::InvalidData.into()
    }
}

pub(crate) fn byte_len(count: usize, max: usize, width: usize) -> Result<usize, Bounds> {
    if count > max || width == 0 {
        return Err(Bounds);
    }
    count.checked_mul(width).ok_or(Bounds)
}

pub(crate) struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    pub(crate) fn take(&mut self, len: usize) -> Result<&'a [u8], Bounds> {
        let (bytes, rest) = self.0.split_at_checked(len).ok_or(Bounds)?;
        self.0 = rest;
        Ok(bytes)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], Bounds> {
        let (bytes, rest) = self.0.split_first_chunk().ok_or(Bounds)?;
        self.0 = rest;
        Ok(*bytes)
    }

    pub(crate) fn byte(&mut self) -> Result<u8, Bounds> {
        Ok(self.array::<1>()?[0])
    }

    pub(crate) fn u16(&mut self) -> Result<u16, Bounds> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, Bounds> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, Bounds> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// Resolve a one-byte reference without consuming an unknown index.
    pub(crate) fn lookup<T: Copy>(&mut self, table: &[T]) -> Result<T, Bounds> {
        let (&index, rest) = self.0.split_first().ok_or(Bounds)?;
        let value = *table.get(usize::from(index)).ok_or(Bounds)?;
        self.0 = rest;
        Ok(value)
    }

    /// Check the smallest possible payload before the caller reserves storage.
    pub(crate) fn count(&mut self, max: usize, min_width: usize) -> Result<usize, Bounds> {
        let (&value, rest) = self.0.split_first().ok_or(Bounds)?;
        let n = usize::from(value);
        if byte_len(n, max, min_width)? > rest.len() {
            return Err(Bounds);
        }
        self.0 = rest;
        Ok(n)
    }

    pub(crate) fn finish(self) -> Result<(), Bounds> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Bounds)
        }
    }
}

/// Build the full I/O error only when crossing a stream or public API boundary.
pub(crate) type WriteResult<T> = Result<T, io::ErrorKind>;

pub(crate) struct Writer<'a> {
    storage: &'a mut [u8],
    used: usize,
}

impl<'a> Writer<'a> {
    #[inline]
    pub(crate) fn new(storage: &'a mut [u8]) -> Self {
        Self { storage, used: 0 }
    }

    /// A short destination leaves the entire field and cursor unchanged.
    #[inline]
    pub(crate) fn put(&mut self, bytes: &[u8]) -> WriteResult<()> {
        let (field, _) = self.storage[self.used..]
            .split_at_mut_checked(bytes.len())
            .ok_or(io::ErrorKind::WriteZero)?;
        field.copy_from_slice(bytes);
        self.used += bytes.len();
        Ok(())
    }

    #[inline]
    pub(crate) fn byte(&mut self, value: u8) -> WriteResult<()> {
        self.put(&[value])
    }

    #[inline]
    pub(crate) fn u16(&mut self, value: u16) -> WriteResult<()> {
        self.put(&value.to_le_bytes())
    }

    #[inline]
    pub(crate) fn u32(&mut self, value: u32) -> WriteResult<()> {
        self.put(&value.to_le_bytes())
    }

    #[inline]
    pub(crate) fn u64(&mut self, value: u64) -> WriteResult<()> {
        self.put(&value.to_le_bytes())
    }

    #[inline]
    pub(crate) fn written(self) -> &'a [u8] {
        &self.storage[..self.used]
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.used
    }
}

/// Keep a fixed record private until every byte has been supplied.
#[inline]
pub(crate) fn fixed<const N: usize>(
    fill: impl FnOnce(&mut Writer<'_>) -> WriteResult<()>,
) -> WriteResult<[u8; N]> {
    let mut record = [0; N];
    let mut out = Writer::new(&mut record);
    fill(&mut out)?;
    if out.len() != N {
        return Err(io::ErrorKind::InvalidData);
    }
    Ok(record)
}
