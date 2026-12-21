//! Isolate sampler LOD selection from the mesh, rasterizer, and alpha threshold.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const SHADER: &str = include_str!("gradient.wgsl");
pub const SIDE: u32 = 2048;
pub const MIPS: u32 = 10;
pub const ROWS: u32 = 12;
pub const COLUMNS: u32 = 256;
const STRIDE: usize = 48;
pub const BYTES: usize = (ROWS * COLUMNS) as usize * STRIDE;
const MODES: [&str; 8] = [
    "level",
    "linear",
    "anisotropic2",
    "anisotropic8",
    "fractional",
    "fractional2",
    "fractional8",
    "manual_mix",
];
const STEP: u8 = 24;

/// BC3 sRGB, one constant alpha per mip, level n maps to code 24*n.
pub fn chain() -> Vec<u8> {
    let mut result = Vec::with_capacity((SIDE * SIDE * 4 / 3) as usize);
    for level in 0..MIPS {
        let start = result.len();
        result.resize(start + (SIDE >> level).pow(2) as usize, 0);
        for block in result[start..].as_chunks_mut::<16>().0 {
            block[0] = level as u8 * STEP;
        }
    }
    result
}

fn derivatives(i: usize) -> [f32; 4] {
    let row = i / COLUMNS as usize;
    let col = i % COLUMNS as usize;
    let major = ((32 + col % 32) << (col / 32)) as f32 / 65536.;
    let minor = major / (1u32 << (row % 6)) as f32;
    if row < 6 {
        [major, 0., 0., minor]
    } else {
        [major * 0.75, major * 0.5, -minor * 0.5, minor * 0.75]
    }
}

pub struct Samples(Vec<[f32; 8]>);
impl Samples {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() == BYTES, "Invalid gradient readback size");
        let mut out = Vec::with_capacity(BYTES / STRIDE);
        for (i, words) in bytes.as_chunks::<STRIDE>().0.iter().enumerate() {
            let mut row = [0.; 8];
            for (v, b) in row.iter_mut().zip(words[..32].as_chunks::<4>().0) {
                *v = f32::from_le_bytes(*b);
                ensure!((0.0..=1.0).contains(v), "Invalid sampled alpha at {i}");
            }
            let xy = words[32..].as_chunks::<4>().0;
            let observed = std::array::from_fn(|j| f32::from_le_bytes(xy[j]));
            ensure!(derivatives(i) == observed, "Incorrect gradient at {i}");
            let mip = i % COLUMNS as usize % MIPS as usize;
            ensure!(
                (row[0] * 255. - (mip as f32 * STEP as f32)).abs() <= 1.,
                "Explicit level {mip} failed at {i}"
            );
            let lod = (i % COLUMNS as usize) as f32 / 32.;
            ensure!(
                (row[7] * 255. - lod * STEP as f32).abs() <= 1.,
                "Explicit blend failed at {i}"
            );
            out.push(row);
        }
        Ok(Self(out))
    }

    pub fn summary(&self) -> Value {
        let mut digest = Sha256::new();
        for v in self.0.as_flattened() {
            digest.update(v.to_le_bytes());
        }
        json!({"samples":self.0.len(),"alpha_code_step":STEP,
                "sha256":format!("{:x}",digest.finalize())})
    }

    pub fn differences(&self, other: &Self) -> Value {
        let mut data = json!({});
        for (lane, name) in MODES.into_iter().enumerate() {
            let mut count = 0;
            let mut peak = 0f32;
            let mut at = None;
            for (i, (a, b)) in self.0.iter().zip(&other.0).enumerate() {
                let diff = (a[lane] - b[lane]).abs();
                count += usize::from(diff > 0.);
                if diff > peak {
                    peak = diff;
                    let row = i / COLUMNS as usize;
                    at = Some(json!({"column":i%COLUMNS as usize,
                        "aspect":1u32<<(row%6),"oblique":row>=6,
                        "alpha":[a[lane],b[lane]]}));
                }
            }
            data[name] = json!({"samples":self.0.len(),"unequal":count,
                "max_mip_equivalent":peak*255./STEP as f32,"worst":at});
        }
        data
    }
}

#[test]
fn gradient_probe_checks_all_explicit_levels_and_separates_samplers() {
    let chain = chain();
    assert_eq!(chain.len(), 5_592_400);
    assert_eq!(chain[2048 * 2048], STEP);
    assert_eq!(chain[chain.len() - 16], STEP * 9);
    let mut buf = vec![0u8; BYTES];
    for (i, w) in buf.as_chunks_mut::<STRIDE>().0.iter_mut().enumerate() {
        w[..4].copy_from_slice(&((i % 256 % 10) as f32 * 24. / 255.).to_le_bytes());
        w[28..32].copy_from_slice(&((i % 256) as f32 / 32. * 24. / 255.).to_le_bytes());
        w[32..].copy_from_slice(derivatives(i).map(f32::to_le_bytes).as_flattened());
    }
    let a = Samples::decode(&buf).unwrap();
    buf[12..16].copy_from_slice(&(24f32 / 255.).to_le_bytes());
    let b = Samples::decode(&buf).unwrap();
    let d = a.differences(&b);
    assert_eq!(d["level"]["unequal"], 0);
    assert_eq!(d["anisotropic2"]["unequal"], 0);
    assert_eq!(d["anisotropic8"]["unequal"], 1);
    assert_eq!(d["anisotropic8"]["max_mip_equivalent"], 1.);
    for offset in [32, STRIDE * 4 + 28, STRIDE] {
        buf[offset + 3] ^= 0x40;
        assert!(Samples::decode(&buf).is_err());
        buf[offset + 3] ^= 0x40;
    }
    buf[STRIDE..STRIDE + 4].fill(0);
    assert!(Samples::decode(&buf).is_err());
    assert!(Samples::decode(&buf[4..]).is_err());
}
