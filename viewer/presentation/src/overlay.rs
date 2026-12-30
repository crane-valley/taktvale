use crate::math::V;
use anyhow::{Result, ensure};

const TRIANGLE: usize = 3 * 40;
// Even an overlay-only frame needs the stage's 256-byte globals.
const MAX_BYTES: usize = (32 << 20) - 256;

fn validate(out: &[u8], colour: V, opacity: &[f32]) -> Result<()> {
    ensure!(
        out.len().is_multiple_of(TRIANGLE),
        "Incomplete overlay triangle"
    );
    ensure!(
        out.len() <= MAX_BYTES,
        "Overlay exceeds stage upload budget"
    );
    ensure!(
        colour
            .array()
            .iter()
            .chain(opacity)
            .all(|c| (0.0..=1.).contains(c)),
        "Overlay colour and opacity must be in 0..=1"
    );
    Ok(())
}

fn append<const N: usize>(
    out: &mut Vec<u8>,
    points: [[f32; 2]; N],
    colour: V,
    opacity: [f32; N],
    indices: &[usize],
) -> Result<()> {
    ensure!(
        out.len() <= MAX_BYTES - 40 * indices.len(),
        "Overlay exceeds stage upload budget"
    );
    ensure!(
        points.iter().flatten().all(|p| p.is_finite()),
        "Non-finite overlay position"
    );
    let V(r, g, b) = colour;
    out.reserve(40 * indices.len());
    for &i in indices {
        let [x, y] = points[i];
        for value in [x, y, 0., 0., 0., 1., r, g, b, opacity[i]] {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(())
}

pub fn triangle(
    out: &mut Vec<u8>,
    points: [[f32; 2]; 3],
    colour: V,
    opacity: [f32; 3],
) -> Result<()> {
    validate(out, colour, &opacity)?;
    append(out, points, colour, opacity, &[0, 1, 2])
}

const QUAD: &[usize] = &[0, 1, 2, 0, 2, 3];

pub fn quad(out: &mut Vec<u8>, points: [[f32; 2]; 4], colour: V, opacity: [f32; 4]) -> Result<()> {
    validate(out, colour, &opacity)?;
    append(out, points, colour, opacity, QUAD)
}

pub fn rect(out: &mut Vec<u8>, bounds: [f32; 4], colour: V, opacity: f32) -> Result<()> {
    validate(out, colour, &[opacity])?;
    append_rect(out, bounds, colour, opacity)
}

fn append_rect(out: &mut Vec<u8>, [x, y, w, h]: [f32; 4], colour: V, opacity: f32) -> Result<()> {
    ensure!(
        w > 0. && h > 0.,
        "Overlay rectangle needs positive dimensions"
    );
    append(
        out,
        [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
        colour,
        [opacity; 4],
        QUAD,
    )
}

pub fn mask(
    out: &mut Vec<u8>,
    [left, top]: [f32; 2],
    scale: f32,
    spans: impl IntoIterator<Item = (u16, u16, u16, f32)>,
    colour: V,
    opacity: f32,
) -> Result<()> {
    ensure!(
        left.is_finite() && top.is_finite(),
        "Non-finite mask origin"
    );
    ensure!(scale.is_finite() && scale > 0., "Invalid mask scale");
    validate(out, colour, &[opacity])?;
    let start = out.len();
    let result = spans.into_iter().try_for_each(|(x, y, width, coverage)| {
        ensure!((0.0..=1.).contains(&coverage), "Invalid mask coverage");
        let x = left + f32::from(x) * scale;
        let y = top + f32::from(y) * scale;
        append_rect(
            out,
            [x, y, f32::from(width) * scale, scale],
            colour,
            opacity * coverage,
        )
    });
    if result.is_err() {
        out.truncate(start);
    }
    result
}

#[cfg(test)]
mod tests;
