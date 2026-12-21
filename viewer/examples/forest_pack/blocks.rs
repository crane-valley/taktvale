//! Four-colour BC3 with a least-squares endpoint fit. Use BC5 for the two normal components.
type Rgba = [u8; 4];
type Block = [Rgba; 16];

fn bc4(block: &Block, k: usize, output: &mut [u8]) {
    let mut lo = 255;
    let mut hi = 0;
    for p in block {
        lo = lo.min(p[k]);
        hi = hi.max(p[k]);
    }
    let mut b = u64::from(hi) | (u64::from(lo) << 8);
    if lo < hi {
        let range = u32::from(hi - lo);
        for (i, p) in block.iter().enumerate() {
            let v = u32::from(hi - p[k]);
            let step = (7 * v + range / 2) / range;
            let index = match step {
                0 => 0,
                7 => 1,
                _ => step + 1,
            };
            b |= u64::from(index) << (16 + i * 3);
        }
    }
    output.copy_from_slice(&b.to_le_bytes());
}
fn quantize(rgb: [i32; 3]) -> (u16, [i32; 3]) {
    let [r, g, b] = rgb.map(|k| k.clamp(0, 255));
    let r = (r * 31 + 127) / 255;
    let g = (g * 63 + 127) / 255;
    let b = (b * 31 + 127) / 255;
    (
        ((r << 11) | (g << 5) | b) as u16,
        [r * 8 + r / 4, g * 4 + g / 16, b * 8 + b / 4],
    )
}

fn colour(block: &Block, output: &mut [u8]) {
    let mut lo = [255; 3];
    let mut hi = [0; 3];
    for p in block {
        for k in 0..3 {
            lo[k] = lo[k].min(i32::from(p[k]));
            hi[k] = hi[k].max(i32::from(p[k]));
        }
    }
    let anchor = (0..3).max_by_key(|&k| hi[k] - lo[k]).unwrap();
    // Choose a diagonal that also works for anti-correlated channels.
    let mut covariance = [0; 3];
    for p in block {
        let v = 2 * i32::from(p[anchor]) - lo[anchor] - hi[anchor];
        for k in 0..3 {
            covariance[k] += v * (2 * i32::from(p[k]) - lo[k] - hi[k]);
        }
    }
    for k in 0..3 {
        if covariance[k] < 0 {
            std::mem::swap(&mut lo[k], &mut hi[k]);
        }
    }
    for round in 0..2 {
        let (a, low) = quantize(lo);
        let (b, high) = quantize(hi);
        let d: [i32; 3] = std::array::from_fn(|i| high[i] - low[i]);
        let span = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).max(1);
        let mut bits = 0u32;
        let (mut aa, mut ab, mut bb) = (0, 0, 0);
        let mut lhs = [0; 3];
        let mut rhs = [0; 3];
        for (i, p) in block.iter().enumerate() {
            let dist = (i32::from(p[0]) - low[0]) * d[0]
                + (i32::from(p[1]) - low[1]) * d[1]
                + (i32::from(p[2]) - low[2]) * d[2];
            let t = ((3 * dist + span / 2) / span).clamp(0, 3);
            bits |= [0u32, 2, 3, 1][t as usize] << (i * 2);
            if round == 0 {
                aa += (3 - t) * (3 - t);
                ab += t * (3 - t);
                bb += t * t;
                for k in 0..3 {
                    lhs[k] += (3 - t) * i32::from(p[k]);
                    rhs[k] += t * i32::from(p[k]);
                }
            }
        }
        let det = aa * bb - ab * ab;
        if det == 0 {
            output[..2].copy_from_slice(&a.to_le_bytes());
            output[2..4].copy_from_slice(&b.to_le_bytes());
            output[4..].copy_from_slice(&bits.to_le_bytes());
            return;
        }
        for k in 0..3 {
            lo[k] = (3 * (lhs[k] * bb - rhs[k] * ab) + det / 2) / det;
            hi[k] = (3 * (rhs[k] * aa - lhs[k] * ab) + det / 2) / det;
        }
    }
}
fn encode(block: &Block, normals: bool, dst: &mut [u8]) {
    if normals {
        bc4(block, 0, &mut dst[..8]);
        bc4(block, 1, &mut dst[8..]);
    } else {
        bc4(block, 3, &mut dst[..8]);
        colour(block, &mut dst[8..]);
    }
}
pub fn level(data: &[Rgba], size: usize, normals: bool, out: &mut Vec<u8>) {
    assert!(size >= 4 && size.is_power_of_two() && data.len() == size * size);
    let at = out.len();
    out.resize(at + data.len(), 0);
    for (slab, row) in data
        .chunks_exact(4 * size)
        .zip(out[at..].chunks_exact_mut(4 * size))
    {
        for (x, bytes) in row.as_chunks_mut::<16>().0.iter_mut().enumerate() {
            let block = std::array::from_fn(|j| slab[(j / 4) * size + 4 * x + j % 4]);
            encode(&block, normals, bytes);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_order_and_block_order() {
        let x =
            std::array::from_fn(|i| [i as u8 * 17, 255 - i as u8 * 17, 128, (i % 2) as u8 * 255]);
        let mut out = [0; 16];
        encode(&x, true, &mut out);
        for (k, chunk) in out.as_chunks::<8>().0.iter().enumerate() {
            assert_eq!(chunk[..2], [255, 0]);
            let bits = u64::from_le_bytes(*chunk);
            for (i, p) in x.iter().enumerate() {
                let z = (bits >> (16 + 3 * i)) & 7;
                let value = match z {
                    0 => 255,
                    1 => 0,
                    _ => 255 * (8 - z) / 7,
                };
                assert!((i32::from(p[k]) - value as i32).abs() < 20);
            }
        }
        let mut pixels = vec![[0, 0, 255, 255]; 64];
        for y in 0..4 {
            pixels[y * 8..y * 8 + 4].fill([255, 0, 0, 192]);
        }
        let mut out = vec![];
        level(&pixels, 8, false, &mut out);
        assert_eq!(out.len(), 64);
        assert_eq!([out[0], out[8], out[9]], [192, 0, 248]);
        assert_eq!([out[16], out[24], out[25]], [255, 31, 0]);
    }
}
