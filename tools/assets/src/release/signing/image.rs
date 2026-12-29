//! Compare the complete linked PE32+ image, including overlays before a signature.
//! Only the checksum, security directory entry and terminal certificate may differ.
use anyhow::{Context, Result, ensure};
use object::{
    LittleEndian as LE,
    pe::{IMAGE_DIRECTORY_ENTRY_SECURITY, ImageDataDirectory, ImageNtHeaders64},
    read::pe::PeFile64,
};
use std::mem::{offset_of, size_of};
use taktvale_pack::Hash;

fn directory(file: &PeFile64<'_>) -> Result<(usize, usize)> {
    let entry = file
        .data_directories()
        .iter()
        .nth(IMAGE_DIRECTORY_ENTRY_SECURITY)
        .context("missing certificate directory")?;
    Ok((
        entry.virtual_address.get(LE) as usize,
        entry.size.get(LE) as usize,
    ))
}

pub(super) fn has_certificate(bytes: &[u8]) -> Result<bool> {
    Ok(directory(&PeFile64::parse(bytes)?)? != (0, 0))
}

// Host trust policy need not reject extra bytes in certificate padding.
// Bound the outer DER sequence here and leave signature validation to the OS.
fn certificate_payload(table: &[u8], length: usize) -> Result<()> {
    let [0x30, size, rest @ ..] = &table[8..length] else {
        anyhow::bail!("missing signed-data sequence")
    };
    let (prefix, size) = match *size {
        1..=127 => (2, usize::from(*size)),
        0x81..=0x84 => {
            let n = usize::from(size & 0x7f);
            let encoded = rest.get(..n).context("truncated certificate size")?;
            let len = encoded
                .iter()
                .fold(0usize, |v, &b| (v << 8) | usize::from(b));
            ensure!(
                encoded[0] != 0 && len >= 128,
                "noncanonical certificate size"
            );
            (2 + n, len)
        }
        _ => anyhow::bail!("invalid certificate size"),
    };
    let end = (8 + prefix)
        .checked_add(size)
        .context("certificate size overflow")?;
    ensure!(
        end <= length && table.len() - end < 8 && table[end..].iter().all(|&b| b == 0),
        "invalid certificate padding"
    );
    Ok(())
}

pub(super) fn identity(bytes: &[u8], signed: bool) -> Result<Hash> {
    let file = PeFile64::parse(bytes)?;
    let nt = file.dos_header().nt_headers_offset() as usize;
    let checksum = nt + offset_of!(ImageNtHeaders64, optional_header.check_sum);
    let security = nt
        + size_of::<ImageNtHeaders64>()
        + IMAGE_DIRECTORY_ENTRY_SECURITY * size_of::<ImageDataDirectory>();
    let (start, size) = directory(&file)?;
    let end = if signed {
        ensure!(
            start.is_multiple_of(8)
                && size.is_multiple_of(8)
                && size > 8
                && bytes.len().checked_sub(size) == Some(start),
            "expected a terminal certificate table"
        );
        let table = &bytes[start..];
        let length = u32::from_le_bytes(table[..4].try_into()?) as usize;
        ensure!(
            (9..=size).contains(&length) && size - length < 8 && table[4..8] == [0, 2, 2, 0],
            "expected one embedded signed-data certificate"
        );
        certificate_payload(table, length)?;
        start
    } else {
        ensure!(
            (start, size) == (0, 0) && bytes.len().is_multiple_of(8),
            "expected an aligned unsigned build"
        );
        bytes.len()
    };
    let header = file.nt_headers();
    let section_end = nt
        + offset_of!(ImageNtHeaders64, optional_header)
        + header.file_header.size_of_optional_header.get(LE) as usize
        + size_of::<object::pe::ImageSectionHeader>()
            * header.file_header.number_of_sections.get(LE) as usize;
    ensure!(
        nt >= 64
            && security + 8 <= end
            && section_end <= end
            && header.optional_header.size_of_headers.get(LE) as usize <= end
            && file.section_table().iter().all(|section| {
                let len = section.size_of_raw_data.get(LE);
                len == 0
                    || u64::from(section.pointer_to_raw_data.get(LE)) + u64::from(len) <= end as u64
            }),
        "invalid PE signing layout"
    );
    let mut digest = blake3::Hasher::new();
    digest.update(&bytes[..checksum]);
    digest.update(&bytes[checksum + 4..security]);
    digest.update(&bytes[security + 8..end]);
    Ok(digest.finalize())
}
