//! A small spatial read, pinned to a receipt from a trusted writer.
use super::*;

/// Follow one entity. Only its page and occupied pages that touch the requested
/// square are needed. The caller must obtain the index digest from a trusted save.
pub fn watch(
    dir: &Path,
    index_sha256: &str,
    entity: u8,
    view_metres: u8,
    radius: u8,
) -> io::Result<Value> {
    let view = scale(view_metres)?;
    if !(1..=5).contains(&entity) || radius > 8 {
        return Err(invalid("Expected entity 1..=5 and radius 0..=8"));
    }
    let files = Reader::shared(dir)?;
    let index = Index::open(&files, Some(index_sha256))?;
    let storage = scale(index.storage_metres)?;
    let home = index
        .pages
        .iter()
        .find(|page| page.entities.contains(&entity))
        .ok_or_else(|| invalid("Unknown resident"))?;
    let mut rows = home.read(&files, storage)?;
    let feet = rows
        .iter()
        .find(|r| r.entity == entity)
        .ok_or_else(|| invalid("Missing observer"))?
        .feet;
    let centre = cell(feet, view);
    let mut pages = 1;
    let mut bytes = home.blob.bytes;
    let r = i64::from(radius);
    // Work in integer units and include the last point before the next cell.
    let min = centre.map(|n| ((n - r) * view).div_euclid(storage));
    let max = centre.map(|n| ((n + r + 1) * view - 1).div_euclid(storage));
    for page in &index.pages {
        if page.cell == home.cell || (0..2).any(|i| page.cell[i] < min[i] || page.cell[i] > max[i])
        {
            continue;
        }
        rows.extend(page.read(&files, storage)?);
        pages += 1;
        bytes += page.blob.bytes;
    }
    rows.retain(|row| {
        let at = cell(row.feet, view);
        (0..2).all(|i| at[i].abs_diff(centre[i]) <= u64::from(radius))
    });
    rows.sort_by_key(|row| row.entity);
    Ok(
        json!({"ok":true,"version":1,"index_sha256":index_sha256,"boundary":index.boundary,
        "tip":index.tip,"entity":entity,"view_metres":view_metres,"radius":radius,"centre":centre,
        "storage_metres":index.storage_metres,"resident_pages":index.pages.len(),
        "read_pages":pages,"resident_bytes_read":bytes,"residents":rows}),
    )
}
