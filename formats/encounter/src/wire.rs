use super::{Result, Table};
use taktvale_encounter_index::{ENTRY, FORMAT, INDEX_BYTES, PREFIX, TABLES, layout};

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
    for (i, (table, stride)) in layout().enumerate() {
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
