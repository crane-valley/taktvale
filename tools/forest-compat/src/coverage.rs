//! Classify alpha-to-coverage and minification differences outside the exact byte checks.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const SHADER: &str = include_str!("coverage.wgsl");
pub const WIDTH: u32 = 256;
pub const HEIGHT: u32 = 8 * 128;
const PANEL: usize = WIDTH as usize * 128;
const NAMES: [&str; 8] = [
    "ramp",
    "lod3",
    "trilinear",
    "anisotropic8",
    "explicit_ramp",
    "explicit_lod3",
    "explicit_trilinear",
    "explicit_anisotropic8",
];

/// A validated capture of the eight panels, before multisample resolve.
pub struct Masks {
    masks: Vec<u8>,
    summary: Value,
}

impl Masks {
    /// Decode the storage buffer written by the read_masks compute entry point.
    pub fn from_readback(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() == PANEL * NAMES.len() * 4,
            "Wrong MSAA readback size"
        );
        let masks = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| {
                ensure!(u32::from_le_bytes(*v) < 16, "Invalid MSAA mask");
                Ok(v[0])
            })
            .collect::<Result<Vec<u8>>>()?;
        let summary = summarize(&masks)?;
        Ok(Self { masks, summary })
    }

    pub fn summary(&self) -> &Value {
        &self.summary
    }

    pub fn differences(&self, other: &Self) -> Value {
        differences(&self.masks, &other.masks)
    }
}

fn summarize(masks: &[u8]) -> Result<Value> {
    ensure!(masks.len() == PANEL * NAMES.len(), "Wrong mask count");
    let mut panels = json!({});
    for (name, data) in NAMES.into_iter().zip(masks.as_chunks::<PANEL>().0) {
        let mut hist = [0usize; 5];
        let mut total = 0;
        let mut counts = Vec::with_capacity(PANEL);
        for (i, &mask) in data.iter().enumerate() {
            ensure!(mask < 16, "Invalid MSAA mask");
            let x = i % WIDTH as usize;
            if name == "ramp" {
                ensure!(
                    (x != 0 || mask == 0) && (x != 255 || mask == 15),
                    "Invalid hardware ramp endpoint {i}"
                );
            }
            if name == "explicit_ramp" {
                ensure!(
                    mask == ((1u8 << ((x + 32) / 64)) - 1),
                    "Explicit sample mask mismatch at {x}"
                );
            }
            let n = mask.count_ones() as usize;
            total += n;
            hist[n] += 1;
            counts.push(n as u8);
        }
        panels[name] = json!({"covered_samples":total,"pixels_by_count":hist,
            "counts_sha256":format!("{:x}",Sha256::digest(&counts)),
            "masks_sha256":format!("{:x}",Sha256::digest(data))});
    }
    Ok(panels)
}

fn differences(a: &[u8], b: &[u8]) -> Value {
    let mut result = json!({});
    for ((name, x), y) in NAMES
        .into_iter()
        .zip(a.as_chunks::<PANEL>().0)
        .zip(b.as_chunks::<PANEL>().0)
    {
        let mut different = 0;
        let mut counts = 0;
        let mut bits = 0;
        for (&p, &q) in x.iter().zip(y) {
            different += usize::from(p != q);
            counts += usize::from(p.count_ones() != q.count_ones());
            bits += (p ^ q).count_ones();
        }
        result[name] = json!({"pixels":PANEL,"different_masks":different,"different_counts":counts,"different_sample_bits":bits});
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mask_identity_and_resolved_coverage_are_distinct() {
        let mut a = vec![0; PANEL * NAMES.len()];
        for row in a[..PANEL]
            .as_chunks_mut::<{ WIDTH as usize }>()
            .0
            .iter_mut()
        {
            row[255] = 15;
        }
        for (i, v) in a[PANEL * 4..PANEL * 5].iter_mut().enumerate() {
            *v = match i % 256 {
                0..32 => 0,
                32..96 => 1,
                96..160 => 3,
                160..224 => 7,
                _ => 15,
            };
        }
        a[PANEL] = 1;
        summarize(&a).unwrap();
        let mut b = a.clone();
        b[PANEL] = 2;
        b[PANEL + 1] = 1;
        let words = |masks: &[u8]| {
            masks
                .iter()
                .flat_map(|&m| u32::from(m).to_le_bytes())
                .collect::<Vec<_>>()
        };
        let x = Masks::from_readback(&words(&a)).unwrap();
        let mut buf = words(&b);
        let y = Masks::from_readback(&buf).unwrap();
        let diff = x.differences(&y);
        assert!(Masks::from_readback(&buf[1..]).is_err());
        buf[4 * PANEL + 1] = 1;
        assert!(Masks::from_readback(&buf).is_err());
        assert_eq!(diff["lod3"]["different_counts"], 1);
        assert_eq!(diff["lod3"]["different_masks"], 2);
        assert_eq!(diff["lod3"]["different_sample_bits"], 3);
        for index in [0, 255, 4 * PANEL + 253] {
            b[index] ^= 1;
            assert!(summarize(&b).is_err());
            b[index] ^= 1;
        }
        assert!(summarize(&b[1..]).is_err());
    }
}
