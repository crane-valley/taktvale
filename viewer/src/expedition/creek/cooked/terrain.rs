//! One coordinate axis and a 16-byte record per vertex. Grid topology and UVs are implicit.
use super::super::ground::{Geometry, Ground, axis, span};
use crate::forest_pack::{STRIDE, fields::Reader};
use anyhow::{Result, ensure};

const RECORD: usize = 16;
pub(super) fn size(lean: bool) -> usize {
    let side = span(lean) as usize + 1;
    side * (4 + side * RECORD)
}

pub(super) fn bake(g: Ground, lean: bool) -> Vec<u8> {
    let geo = Geometry::terrain(g, lean);
    let mut out = Vec::with_capacity(size(lean));
    let (rows, _) = geo.bytes.as_chunks::<STRIDE>();
    for v in &rows[..=span(lean) as usize] {
        out.extend(&v[..4]);
    }
    for v in rows {
        out.extend(&v[4..8]);
        out.extend(&v[12..15]);
        out.extend(&v[16..19]);
        out.extend(&v[28..34]);
    }
    out
}

fn direction(bytes: &[u8]) -> bool {
    let length: i32 = bytes.iter().map(|b| i32::from(*b as i8).pow(2)).sum();
    (126 * 126..=128 * 128).contains(&length) && !bytes.contains(&128)
}

pub(super) fn restore(data: &[u8], lean: bool) -> Result<Geometry> {
    ensure!(data.len() == size(lean), "Wrong terrain size");
    let n = span(lean);
    let mut input = Reader(data);
    let mut coords = Vec::with_capacity(n as usize + 1);
    for i in 0..=n {
        let [x] = input.floats()?;
        ensure!(
            (x - axis(i as f32 / n as f32)).abs() <= 0.0001,
            "Wrong terrain grid"
        );
        coords.push(x.to_le_bytes());
    }
    let mut bytes = Vec::with_capacity(coords.len() * coords.len() * STRIDE);
    for z in &coords {
        for x in &coords {
            let v = input.take(RECORD)?;
            let height = f32::from_le_bytes(v[..4].try_into()?);
            ensure!(
                height.abs() <= 64.
                    && direction(&v[4..7])
                    && direction(&v[7..10])
                    && (v[5] as i8) > 0
                    && (v[7] as i8) > 0
                    && v[11] < 128
                    && v[13] < 128
                    && v[15] < 128,
                "Invalid terrain vertex"
            );
            bytes.extend(x);
            bytes.extend(&v[..4]);
            bytes.extend(z);
            for d in [&v[4..7], &v[7..10]] {
                bytes.extend(d);
                bytes.push(129);
            }
            bytes.extend(x);
            bytes.extend(z);
            bytes.extend(&v[10..16]);
            bytes.extend([0, 0]);
        }
    }
    input.end()?;
    let mut geo = Geometry::default();
    geo.indices.reserve_exact(n as usize * n as usize * 6);
    geo.grid(n, n, |_, _, _| {});
    geo.bytes = bytes;
    Ok(geo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creek::Scene;
    #[test]
    fn same_upload_and_topology_after_cook() -> Result<()> {
        let ground = Ground::new(&Scene::read(None)?);
        for lean in [true, false] {
            let source = Geometry::terrain(ground, lean);
            let mut wire = bake(ground, lean);
            let restored = restore(&wire, lean)?;
            assert!(source.bytes == restored.bytes);
            assert!(source.indices == restored.indices);
            assert!(restore(&wire, !lean).is_err());
            assert!(restore(&wire[1..], lean).is_err());
            let i = (span(lean) as usize + 1) * 4;
            wire[i..i + 4].copy_from_slice(&f32::NAN.to_le_bytes());
            assert!(restore(&wire, lean).is_err());
            wire[..4].fill(0);
            assert!(restore(&wire, lean).is_err());
        }
        Ok(())
    }
}
