use std::io;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bounds;

#[derive(Debug, Eq, PartialEq)]
pub enum DecodeError {
    Length,
    Tag,
    Reserved,
}

impl From<Bounds> for DecodeError {
    fn from(_: Bounds) -> Self {
        Self::Length
    }
}

impl From<Bounds> for io::Error {
    fn from(_: Bounds) -> Self {
        io::ErrorKind::InvalidData.into()
    }
}

pub fn byte_len(count: usize, max: usize, width: usize) -> Result<usize, Bounds> {
    if count > max || width == 0 {
        return Err(Bounds);
    }
    count.checked_mul(width).ok_or(Bounds)
}

pub struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8], Bounds> {
        let (bytes, rest) = self.0.split_at_checked(len).ok_or(Bounds)?;
        self.0 = rest;
        Ok(bytes)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], Bounds> {
        let (bytes, rest) = self.0.split_first_chunk().ok_or(Bounds)?;
        self.0 = rest;
        Ok(*bytes)
    }

    pub fn byte(&mut self) -> Result<u8, Bounds> {
        Ok(self.array::<1>()?[0])
    }

    pub fn u16(&mut self) -> Result<u16, Bounds> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, Bounds> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64, Bounds> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn lookup<T: Copy>(&mut self, table: &[T]) -> Result<T, Bounds> {
        let (&index, rest) = self.0.split_first().ok_or(Bounds)?;
        let value = *table.get(usize::from(index)).ok_or(Bounds)?;
        self.0 = rest;
        Ok(value)
    }

    pub fn count(&mut self, max: usize, min_width: usize) -> Result<usize, Bounds> {
        let (&value, rest) = self.0.split_first().ok_or(Bounds)?;
        let n = usize::from(value);
        if byte_len(n, max, min_width)? > rest.len() {
            return Err(Bounds);
        }
        self.0 = rest;
        Ok(n)
    }

    pub fn finish(self) -> Result<(), Bounds> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Bounds)
        }
    }
}

pub type WriteResult<T> = Result<T, io::ErrorKind>;

pub struct Writer<'a> {
    storage: &'a mut [u8],
    used: usize,
}

impl<'a> Writer<'a> {
    #[inline]
    pub fn new(storage: &'a mut [u8]) -> Self {
        Self { storage, used: 0 }
    }

    #[inline]
    pub fn put(&mut self, bytes: &[u8]) -> WriteResult<()> {
        let (field, _) = self.storage[self.used..]
            .split_at_mut_checked(bytes.len())
            .ok_or(io::ErrorKind::WriteZero)?;
        field.copy_from_slice(bytes);
        self.used += bytes.len();
        Ok(())
    }

    #[inline]
    pub fn byte(&mut self, value: u8) -> WriteResult<()> {
        self.put(&[value])
    }

    #[inline]
    pub fn u16(&mut self, value: u16) -> WriteResult<()> {
        self.put(&value.to_le_bytes())
    }

    #[inline]
    pub fn u32(&mut self, value: u32) -> WriteResult<()> {
        self.put(&value.to_le_bytes())
    }

    #[inline]
    pub fn u64(&mut self, value: u64) -> WriteResult<()> {
        self.put(&value.to_le_bytes())
    }

    #[inline]
    pub fn written(self) -> &'a [u8] {
        &self.storage[..self.used]
    }

    #[inline]
    pub fn used(&self) -> usize {
        self.used
    }
}

#[inline]
pub fn fixed<const N: usize>(
    fill: impl FnOnce(&mut Writer<'_>) -> WriteResult<()>,
) -> WriteResult<[u8; N]> {
    let mut record = [0; N];
    let mut out = Writer::new(&mut record);
    fill(&mut out)?;
    if out.used() != N {
        return Err(io::ErrorKind::InvalidData);
    }
    Ok(record)
}
