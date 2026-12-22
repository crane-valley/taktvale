//! Compare spatial coverage on the same camera against a 3x linear-light reference.
use anyhow::{Result, ensure};
use serde_json::{Value, json};

const EDGE: f64 = 0.04;
const SCALE: usize = 3;
pub struct Image {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}
impl Image {
    fn pixels(&self) -> &[[u8; 4]] {
        self.rgba.as_chunks::<4>().0
    }
    fn validate(&self) -> Result<()> {
        let [w, h] = self.size;
        ensure!(
            (1..=4096).contains(&w)
                && (1..=4096).contains(&h)
                && self.rgba.len() == w * h * 4
                && self.pixels().iter().all(|p| p[3] == 255),
            "Expected opaque RGBA8 stage pixels"
        );
        Ok(())
    }
}

fn linear(code: u8) -> f64 {
    let s = f64::from(code) / 255.;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_code(x: f64) -> u8 {
    let s = if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (s * 255.).round() as u8
}

fn luma([r, g, b]: [f64; 3]) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn downsample(reference: &Image, lut: &[f64; 256]) -> Vec<[f64; 3]> {
    let [width, height] = reference.size;
    let mut pixels = Vec::with_capacity(width / SCALE * (height / SCALE));
    let input = reference.pixels();
    for y in (0..height).step_by(SCALE) {
        for x in (0..width).step_by(SCALE) {
            let mut sum = [0.; 3];
            for dy in 0..SCALE {
                for dx in 0..SCALE {
                    let [r, g, b, _] = input[(y + dy) * width + x + dx];
                    sum[0] += lut[usize::from(r)];
                    sum[1] += lut[usize::from(g)];
                    sum[2] += lut[usize::from(b)];
                }
            }
            pixels.push(sum.map(|v| v / ((SCALE * SCALE) as f64)));
        }
    }
    pixels
}

fn edge_at(ref_rgb: &[[f64; 3]], size: [usize; 2], i: usize) -> bool {
    let [w, h] = size;
    let (x, y) = (i % w, i / w);
    let centre = luma(ref_rgb[i]);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < w).then(|| i + 1),
        (y > 0).then(|| i - w),
        (y + 1 < h).then(|| i + w),
    ]
    .into_iter()
    .flatten()
    .any(|j| (luma(ref_rgb[j]) - centre).abs() >= EDGE)
}

struct Stats {
    abs_codes: [u64; 256],
    linear_abs: f64,
}

impl Stats {
    fn new() -> Self {
        Self {
            abs_codes: [0; 256],
            linear_abs: 0.,
        }
    }

    fn observe(&mut self, actual: [u8; 4], reference: [f64; 3], codes: [u8; 3], lut: &[f64; 256]) {
        for i in 0..3 {
            self.abs_codes[usize::from(actual[i].abs_diff(codes[i]))] += 1;
            self.linear_abs += (lut[usize::from(actual[i])] - reference[i]).abs();
        }
    }

    fn report(&self) -> Value {
        let n: u64 = self.abs_codes.iter().sum();
        if n == 0 {
            return json!({"pixels":0, "srgb_code_mae":null, "srgb_code_rms":null,
                "srgb_code_p95":null, "srgb_code_p99":null, "linear_rgb_mae":null});
        }
        let quantile = |percentage| {
            let rank = (n * percentage as u64).div_ceil(100);
            let mut cumulative = 0;
            self.abs_codes
                .iter()
                .position(|&count| {
                    cumulative += count;
                    cumulative >= rank
                })
                .expect("quantile of a non-empty histogram")
        };
        let (absolute, squared) =
            self.abs_codes
                .iter()
                .enumerate()
                .fold((0, 0), |(a, b), (i, &count)| {
                    let i = i as u64;
                    (a + i * count, b + i * i * count)
                });
        json!({
            "pixels": n / 3,
            "srgb_code_mae": absolute as f64 / n as f64,
            "srgb_code_rms": (squared as f64 / n as f64).sqrt(),
            "srgb_code_p95": quantile(95),
            "srgb_code_p99": quantile(99),
            "linear_rgb_mae": self.linear_abs / n as f64
        })
    }
}

fn reference_size(size: [usize; 2]) -> [usize; 2] {
    size.map(|v| v * SCALE)
}

pub fn compare(one: Image, four: Image, reference: Image) -> Result<Value> {
    one.validate()?;
    four.validate()?;
    reference.validate()?;
    let size = one.size;
    ensure!(
        four.size == size && reference.size == reference_size(size),
        "Unexpected coverage dimensions"
    );
    let lut = std::array::from_fn(|i| linear(i as u8));
    let reference_rgb = downsample(&reference, &lut);
    drop(reference);
    let [mut all_one, mut edge_one, mut all_four, mut edge_four] =
        std::array::from_fn(|_| Stats::new());
    for (i, &reference) in reference_rgb.iter().enumerate() {
        let codes = reference.map(srgb_code);
        let [a, b] = [one.pixels()[i], four.pixels()[i]];
        all_one.observe(a, reference, codes, &lut);
        all_four.observe(b, reference, codes, &lut);
        if edge_at(&reference_rgb, size, i) {
            edge_one.observe(a, reference, codes, &lut);
            edge_four.observe(b, reference, codes, &lut);
        }
    }
    Ok(json!({
        "size": size, "reference_scale": SCALE, "edge_linear_luma_threshold": EDGE,
        "one": {"all": all_one.report(), "edges": edge_one.report()},
        "four": {"all": all_four.report(), "edges": edge_four.report()}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(size: [usize; 2], c: u8) -> Image {
        Image {
            size,
            rgba: [c, c, c, 255].repeat(size[0] * size[1]),
        }
    }
    #[test]
    fn reference_is_linear_light_and_empty_edges_are_null() {
        let mut reference = solid([3, 3], 0);
        reference.rgba[..4].fill(255);
        let code = srgb_code(1. / 9.);
        assert_eq!(code, 94);
        let out = compare(solid([1, 1], 0), solid([1, 1], code), reference).unwrap();
        assert_eq!(out["one"]["all"]["srgb_code_p99"], code);
        assert_eq!(out["one"]["all"]["srgb_code_mae"], f64::from(code));
        assert!((out["one"]["all"]["linear_rgb_mae"].as_f64().unwrap() - 1. / 9.).abs() < 1e-12);
        assert_eq!(out["four"]["all"]["srgb_code_rms"], 0.);
        assert_eq!(out["four"]["edges"]["pixels"], 0);
        assert!(out["four"]["edges"]["linear_rgb_mae"].is_null());
    }

    #[test]
    fn edges_are_reference_only_and_percentiles_use_channel_errors() {
        let mut reference = solid([9, 3], 0);
        for row in reference.rgba.as_chunks_mut::<36>().0 {
            row[24..].fill(255);
        }
        let same = Image {
            size: [3, 1],
            rgba: vec![0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255],
        };
        let out = compare(solid([3, 1], 0), same, reference).unwrap();
        assert_eq!(out["one"]["edges"]["pixels"], 2);
        assert_eq!(out["four"]["edges"]["pixels"], 2);
        assert_eq!(out["one"]["edges"]["srgb_code_p95"], 255);
        assert_eq!(out["four"]["edges"]["srgb_code_p99"], 0);
    }

    #[test]
    fn reject_ambiguous_inputs() {
        let bad = |one| compare(one, solid([1, 1], 0), solid([3, 3], 0)).is_err();
        let mut image = solid([1, 1], 0);
        image.rgba[3] = 254;
        assert!(bad(image));
        assert!(bad(Image {
            size: [1, 1],
            rgba: vec![255; 5]
        }));
        assert!(bad(solid([1, 2], 0)));
        assert!(compare(solid([1, 1], 0), solid([1, 1], 0), solid([4, 3], 0)).is_err());
    }
}
