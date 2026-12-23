use crate::Result;
use taktvale_action::frontier::Cell;

pub(crate) fn cell(bytes: &mut Vec<u8>, [x, z]: Cell) {
    bytes.extend(x.to_le_bytes());
    bytes.extend(z.to_le_bytes());
}

pub(crate) fn hash_bytes(id: &str) -> Result<[u8; 32]> {
    if id.len() != 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9'|b'a'..=b'f')) {
        return Err("invalid_id");
    }
    let mut out = [0; 32];
    for (n, v) in out.iter_mut().enumerate() {
        *v = u8::from_str_radix(&id[n * 2..n * 2 + 2], 16).map_err(|_| "invalid_id")?;
    }
    Ok(out)
}

pub(crate) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (first, rest) = self.0.split_at_checked(n).ok_or("short_product")?;
        self.0 = rest;
        Ok(first)
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| "short_product")
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    pub fn word(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn number(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub fn signed(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    pub fn cell(&mut self) -> Result<Cell> {
        Ok([self.signed()?, self.signed()?])
    }
}
