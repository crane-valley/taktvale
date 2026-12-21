use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{ffi::OsStr, sync::OnceLock};

const EDGE: f32 = 0.04;
const BINS_PER_UNIT: f32 = 4096.;
const BINS: usize = 16_385;

#[derive(Clone, Copy)]
pub(super) struct Roi {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Roi {
    pub(super) fn parse(value: Option<&OsStr>, [w, h]: [u32; 2]) -> Result<Self> {
        let (w, h) = (w as usize, h as usize);
        let Some(value) = value else {
            return Ok(Self {
                x: 0,
                y: 0,
                width: w,
                height: h,
            });
        };
        let mut parts = value
            .to_str()
            .context("ROI must use ASCII X,Y,W,H")?
            .split(',');
        let mut next =
            || -> Result<usize> { Ok(parts.next().context("Expected ROI X,Y,W,H")?.parse()?) };
        let (x, y, width, height) = (next()?, next()?, next()?, next()?);
        ensure!(
            parts.next().is_none()
                && width > 0
                && height > 0
                && x.checked_add(width).is_some_and(|right| right <= w)
                && y.checked_add(height).is_some_and(|bottom| bottom <= h),
            "ROI is empty or outside the subject"
        );
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }

    pub(super) fn coordinates(self) -> [usize; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

fn linear_table() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let x = i as f32 / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

pub(super) fn luminance(pixels: &[u8], width: u32, roi: Roi, scale: usize) -> Vec<f32> {
    let width = width as usize;
    let table = linear_table();
    let pixels = pixels.as_chunks::<4>().0;
    let sample = |x: usize, y: usize| {
        let [r, g, b, _] = pixels[y * width + x];
        0.2126 * table[r as usize] + 0.7152 * table[g as usize] + 0.0722 * table[b as usize]
    };
    let mut luma = Vec::with_capacity(roi.width * roi.height);
    for y in roi.y..roi.y + roi.height {
        for x in roi.x..roi.x + roi.width {
            luma.push(if scale == 1 {
                sample(x, y)
            } else {
                let x = x * 2;
                let y = y * 2;
                (sample(x, y) + sample(x + 1, y) + sample(x, y + 1) + sample(x + 1, y + 1)) * 0.25
            });
        }
    }
    luma
}

struct Absolute {
    bins: Box<[u64]>,
    total: u64,
    sum: f64,
    max: f32,
}
impl Absolute {
    fn new() -> Self {
        Self {
            bins: vec![0; BINS].into_boxed_slice(),
            total: 0,
            sum: 0.,
            max: 0.,
        }
    }
    fn add(&mut self, delta: f32) {
        let v = delta.abs();
        self.bins[((v * BINS_PER_UNIT).round() as usize).min(BINS - 1)] += 1;
        self.total += 1;
        self.sum += f64::from(v);
        self.max = self.max.max(v);
    }
    fn report(&self) -> Value {
        if self.total == 0 {
            return Value::Null;
        }
        let percentile = |p: u64| {
            let rank = (self.total * p).div_ceil(100);
            let mut cumulative = 0;
            let bin = self
                .bins
                .iter()
                .position(|&count| {
                    cumulative += count;
                    cumulative >= rank
                })
                .expect("Nonempty error histogram");
            bin as f32 / BINS_PER_UNIT
        };
        json!({"samples":self.total,"mean":self.sum/self.total as f64,
            "p95":percentile(95),"p99":percentile(99),"max":self.max})
    }
}

fn gradient(values: &[f32], i: usize, stride: usize) -> f32 {
    (values[i + 1] - values[i - 1]).hypot(values[i + stride] - values[i - stride]) * 0.5
}

fn fraction(n: u64, d: u64) -> Option<f64> {
    (d > 0).then(|| n as f64 / d as f64)
}

pub(super) struct Metrics {
    width: usize,
    height: usize,
    frames: usize,
    previous: Vec<f32>,
    earlier: Vec<f32>,
    previous_gradient: Vec<f32>,
    error: Absolute,
    d1: Absolute,
    d2: Absolute,
    subject_edges: f64,
    reference_edges: f64,
    edge_samples: u64,
    disappeared: u64,
    retained: u64,
    appeared: u64,
    weak: u64,
}

impl Metrics {
    pub(super) fn new(roi: Roi) -> Self {
        let n = roi.width * roi.height;
        Self {
            width: roi.width,
            height: roi.height,
            frames: 0,
            previous: vec![0.; n],
            earlier: vec![0.; n],
            previous_gradient: vec![0.; n],
            error: Absolute::new(),
            d1: Absolute::new(),
            d2: Absolute::new(),
            subject_edges: 0.,
            reference_edges: 0.,
            edge_samples: 0,
            disappeared: 0,
            retained: 0,
            appeared: 0,
            weak: 0,
        }
    }
    pub(super) fn frame(&mut self, subject: &[f32], reference: &[f32]) {
        for (i, (&a, &b)) in subject.iter().zip(reference).enumerate() {
            let e = a - b;
            self.error.add(e);
            if self.frames > 0 {
                self.d1.add(e - self.previous[i]);
            }
            if self.frames > 1 {
                self.d2.add(e - 2. * self.previous[i] + self.earlier[i]);
            }
            self.earlier[i] = self.previous[i];
            self.previous[i] = e;
        }
        for y in 1..self.height.saturating_sub(1) {
            for x in 1..self.width.saturating_sub(1) {
                let i = y * self.width + x;
                let a = gradient(subject, i, self.width);
                let b = gradient(reference, i, self.width);
                if b >= EDGE {
                    self.edge_samples += 1;
                    self.subject_edges += f64::from(a);
                    self.reference_edges += f64::from(b);
                }
                if self.frames > 0 {
                    let prev = self.previous_gradient[i];
                    if prev >= EDGE && b <= EDGE * 0.5 {
                        self.disappeared += 1;
                        self.retained += u64::from(a >= EDGE);
                    }
                    if prev <= EDGE * 0.5 && b >= EDGE {
                        self.appeared += 1;
                        self.weak += u64::from(a <= EDGE * 0.5);
                    }
                }
                self.previous_gradient[i] = b;
            }
        }
        self.frames += 1;
    }
    pub(super) fn report(&self) -> Value {
        json!({"same_frame_luma_error":self.error.report(),
        "signed_error_first_difference":self.d1.report(),
        "signed_error_second_difference":self.d2.report(),
        "reference_edges":{
            "samples":self.edge_samples,
            "subject_to_reference_gradient_ratio":(self.edge_samples>0).then(||self.subject_edges/self.reference_edges),
            "high_threshold":EDGE,"low_threshold":EDGE*0.5,
            "disappeared":self.disappeared,"subject_edge_retained":self.retained,
            "retained_fraction":fraction(self.retained,self.disappeared),
            "appeared":self.appeared,"subject_new_edge_weak":self.weak,
            "weak_fraction":fraction(self.weak,self.appeared)
        }})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_average_is_linear_light_and_roi_selects_the_correct_pixel() {
        let roi = Roi::parse(Some(OsStr::new("1,0,1,1")), [2, 1]).unwrap();
        let mut rgba = vec![0; 4 * 2 * 4];
        for i in [2, 7] {
            rgba[i * 4..i * 4 + 4].fill(255);
        }
        assert!((luminance(&rgba, 4, roi, 2)[0] - 0.5).abs() < 1e-6);
        assert!(Roi::parse(Some(OsStr::new("1,0,2,1")), [2, 1]).is_err());
        assert!(Roi::parse(Some(OsStr::new("0,0,0,1")), [2, 1]).is_err());
    }

    #[test]
    fn signed_error_differences_hold_offset_and_track_alternation() {
        let roi = Roi::parse(None, [1, 1]).unwrap();
        let mut metrics = Metrics::new(roi);
        metrics.frame(&[0.25], &[0.]);
        assert!(metrics.report()["signed_error_first_difference"].is_null());
        metrics.frame(&[0.75], &[0.5]);
        assert_eq!(
            metrics.report()["signed_error_first_difference"]["mean"],
            0.
        );
        metrics.frame(&[0.25], &[0.5]);
        assert_eq!(
            metrics.report()["signed_error_second_difference"]["mean"],
            0.5
        );
    }

    #[test]
    fn separates_blunting_from_lingering_reference_edges() {
        let roi = Roi::parse(None, [3, 3]).unwrap();
        let edge = [0., 0., 1.].repeat(3);
        let blur = [0.25, 0.5, 0.75].repeat(3);
        let clear = [0.; 9];
        let mut metrics = Metrics::new(roi);
        metrics.frame(&blur, &edge);
        assert_eq!(
            metrics.report()["reference_edges"]["subject_to_reference_gradient_ratio"],
            0.5
        );
        metrics.frame(&edge, &clear);
        metrics.frame(&clear, &edge);
        let r = metrics.report();
        assert_eq!(r["reference_edges"]["retained_fraction"], 1.);
        assert_eq!(r["reference_edges"]["weak_fraction"], 1.);
    }
}
