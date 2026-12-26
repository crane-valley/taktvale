use super::{ENTRY, FORMAT, HEADER, Index, Kind, ROWS, input::run_count};
use crate::{Result, game, identity, plan, record::hash_bytes};

fn number(out: &mut Vec<u8>, value: usize) -> Result<()> {
    out.extend(
        u32::try_from(value)
            .map_err(|_| "index_limit")?
            .to_le_bytes(),
    );
    Ok(())
}

fn entry(out: &mut Vec<u8>, offset: usize, bytes: &[u8], first: u32, count: u32) -> Result<()> {
    number(out, offset)?;
    number(out, bytes.len())?;
    out.extend(first.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(blake3::hash(bytes).as_bytes());
    Ok(())
}

/// Offline only. Reuse each full reader, including replay, before minting any ranges.
pub fn build(product: &[u8], expected: &str) -> Result<Vec<u8>> {
    let (kind, count, prefix) = if product.starts_with(crate::FORMAT.as_bytes()) {
        let loaded = crate::open(product, expected)?;
        let kind = match loaded.input_encoding {
            "runs" => Kind::Runs,
            "dense" => Kind::Dense,
            _ => return Err("index_encoding"),
        };
        (
            kind,
            loaded.recording.local().tick,
            product.len() - loaded.input_bytes,
        )
    } else if product.starts_with(plan::FORMAT.as_bytes()) {
        let loaded = plan::open(product, expected)?;
        let count = loaded.plan.inputs.len();
        (
            Kind::Plan,
            count as u32,
            product.len() - count * Kind::Plan.stride()?,
        )
    } else if product.starts_with(game::FORMAT.as_bytes()) {
        let loaded = game::open(product, expected)?;
        let mut out = header(product, expected, 0, 0, 3)?;
        entry(&mut out, 0, &product[..game::HEADER], 0, 0)?;
        entry(&mut out, game::HEADER, loaded.product, 0, 0)?;
        entry(
            &mut out,
            game::HEADER + loaded.product.len(),
            loaded.scene,
            0,
            0,
        )?;
        return checked(out);
    } else {
        return Err("index_product");
    };

    let stride = kind.stride()?;
    let (initial, table) = product.split_at_checked(prefix).ok_or("index_prefix")?;
    let pages = table.chunks(ROWS * stride);
    let mut out = header(
        product,
        expected,
        count,
        u32::from(kind == Kind::Runs),
        1 + pages.len(),
    )?;
    entry(&mut out, 0, initial, 0, 0)?;
    let mut first = 0u32;
    let mut offset = prefix;
    for bytes in pages {
        let n = if kind == Kind::Runs {
            run_count(bytes)?
        } else {
            (bytes.len() / stride) as u32
        };
        entry(&mut out, offset, bytes, first, n)?;
        first = first.checked_add(n).ok_or("index_logical")?;
        offset += bytes.len();
    }
    checked(out)
}

fn header(
    product: &[u8],
    expected: &str,
    count: u32,
    encoding: u32,
    entries: usize,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(HEADER + ENTRY * entries);
    out.extend(FORMAT.as_bytes());
    out.extend(&product[..8]);
    number(&mut out, product.len())?;
    out.extend(count.to_le_bytes());
    out.extend(encoding.to_le_bytes());
    number(&mut out, entries)?;
    out.extend(hash_bytes(expected)?);
    Ok(out)
}

fn checked(out: Vec<u8>) -> Result<Vec<u8>> {
    Index::open(&out, &identity(&out))?;
    Ok(out)
}
