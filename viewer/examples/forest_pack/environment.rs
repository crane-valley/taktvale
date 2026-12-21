//! Convert the two locked latitude-longitude RGBE probes to filtered RGB9E5 and diffuse light.
use crate::{sources::Sources, write::Writer};
use anyhow::{Context, Result, ensure};
use std::{
    f64::consts::{PI, TAU},
    io::Read,
};

type Rgb = [f32; 3];
const W: usize = 2048;
const H: usize = 1024;

fn channel(input: &mut &[u8], row: &mut [u8]) -> Result<()> {
    let mut at = 0;
    while at < row.len() {
        let mut b = [0];
        input.read_exact(&mut b)?;
        let run = b[0] > 128;
        let count = if run { b[0] - 128 } else { b[0] } as usize;
        ensure!(count > 0 && at + count <= row.len(), "Invalid RGBE packet");
        let dst = &mut row[at..at + count];
        if run {
            input.read_exact(&mut b)?;
            dst.fill(b[0]);
        } else {
            input.read_exact(dst)?;
        }
        at += count;
    }
    Ok(())
}
fn rgbe(bytes: &[u8]) -> Result<Vec<Rgb>> {
    let mark = b"FORMAT=32-bit_rle_rgbe\n\n-Y 1024 +X 2048\n";
    let i = bytes
        .windows(mark.len())
        .take(512)
        .position(|s| s == mark)
        .context("Unknown HDR format")?;
    let mut rest = &bytes[i + mark.len()..];
    let mut rows = [[0u8; W]; 4];
    let mut out = Vec::with_capacity(W * H);
    for _ in 0..H {
        let mut header = [0; 4];
        rest.read_exact(&mut header)?;
        ensure!(header == [2, 2, 8, 0], "Unexpected HDR row");
        for c in &mut rows {
            channel(&mut rest, c)?;
        }
        for (x, &e) in rows[3].iter().enumerate() {
            let factor = if e == 0 {
                0.
            } else {
                2f32.powi(i32::from(e) - 136)
            };
            out.push(std::array::from_fn(|c| f32::from(rows[c][x]) * factor));
        }
    }
    ensure!(rest.is_empty(), "Unexpected HDR trailer");
    Ok(out)
}
fn store(rgb: Rgb) -> u32 {
    let peak = rgb.into_iter().fold(0., f32::max).min(65408.);
    let mut e = ((peak.to_bits() >> 23) as i32 - 127 + 16).clamp(0, 31);
    if peak * 2f32.powi(24 - e) >= 511.5 && e < 31 {
        e += 1;
    }
    let scale = 2f32.powi(24 - e);
    let [r, g, b] = rgb.map(|c| (c * scale + 0.5).min(511.) as u32);
    r | (g << 9) | (b << 18) | ((e as u32) << 27)
}
fn mips(mut data: Vec<Rgb>) -> Vec<u8> {
    let (mut w, mut h) = (W, H);
    let mut packed = Vec::with_capacity(W * H * 6);
    loop {
        for &c in &data {
            packed.extend(store(c).to_le_bytes());
        }
        if w == 1 {
            break;
        }
        let mut next = Vec::with_capacity(data.len() / 4);
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let a = y * w + x;
                let b = (y + 1).min(h - 1) * w + x;
                next.push(std::array::from_fn(|i| {
                    0.25 * (data[a][i] + data[a + 1][i] + data[b][i] + data[b + 1][i])
                }));
            }
        }
        data = next;
        w /= 2;
        h = (h / 2).max(1);
    }
    packed
}

// The nine real SH bases include the clamped cosine convolution divided by pi.
fn integrate(pixels: &mut [Rgb]) -> ([[f32; 3]; 9], Rgb) {
    let light = |p: &Rgb| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let mut values = pixels.iter().map(light).collect::<Vec<_>>();
    let quantile = values.len() * 99 / 100;
    let high = (*values.select_nth_unstable_by(quantile, f32::total_cmp).1).max(0.0001);
    let mut sun = [0., 1., 0.];
    let mut peak = 0.;
    let mut coeff = [[0f64; 3]; 9];
    let angles: Vec<_> = (0..W)
        .map(|x| ((x as f64 + 0.5) * TAU / W as f64 - PI).sin_cos())
        .collect();
    for (j, row) in pixels.as_chunks::<W>().0.iter().enumerate() {
        let (r, y) = ((j as f64 + 0.5) * PI / H as f64).sin_cos();
        let area = TAU * PI * r / (W * H) as f64;
        for (&p, &(s, c)) in row.iter().zip(&angles) {
            let (x, z) = (r * s, -r * c);
            let a = light(&p);
            if y > 0.05 && a > peak {
                peak = a;
                sun = [x as f32, y as f32, z as f32];
            }
            let cosine = [
                0.282095,
                0.325735 * x,
                0.325735 * y,
                0.325735 * z,
                0.273137 * x * y,
                0.273137 * y * z,
                0.078848 * (3. * y * y - 1.),
                0.273137 * x * z,
                0.136569 * (x * x - z * z),
            ];
            let w = area * f64::from(high / a.max(high));
            for (dst, b) in coeff.iter_mut().zip(cosine) {
                for (v, c) in dst.iter_mut().zip(p) {
                    *v += w * b * f64::from(c);
                }
            }
        }
    }
    let avg = coeff[0].map(|v| v as f32 * 0.282095);
    let exposure = 0.18 / light(&avg).max(0.000001);
    for rgb in pixels {
        for v in rgb {
            *v = (*v * exposure).min(65000.);
        }
    }
    (coeff.map(|v| v.map(|c| c as f32 * exposure)), sun)
}
pub fn bake(src: &Sources, out: &mut Writer) -> Result<()> {
    for id in ["monks_forest", "mossy_forest"] {
        let mut values = rgbe(&src.read(id, "hdri.hdr")?)?;
        let (coeff, sun) = integrate(&mut values);
        out.sky(id, coeff, sun, &mips(values))?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decode_mixed_hdr_runs_and_reject_overruns() {
        let mut dst = [0; 6];
        channel(&mut &[2, 1, 3, 132, 8][..], &mut dst).unwrap();
        assert_eq!(dst, [1, 3, 8, 8, 8, 8]);
        for bad in [&[0, 0][..], &[135, 0], &[132, 2, 4]] {
            assert!(channel(&mut &bad[..], &mut dst).is_err());
        }
    }
    #[test]
    fn packed_probe_preserves_highlights() {
        for c in [[0.; 3], [1., 0.5, 0.25], [30000., 6000., 500.], [0.018; 3]] {
            let bits = store(c);
            let step = 2f32.powi((bits >> 27) as i32 - 24);
            for (i, v) in c.into_iter().enumerate() {
                let restored = ((bits >> (9 * i)) & 511) as f32 * step;
                assert!((v - restored).abs() <= step);
            }
        }
    }
}
