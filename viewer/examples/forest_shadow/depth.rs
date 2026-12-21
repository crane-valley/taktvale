use crate::{DEPTH_BYTES, DIM, hash};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

pub(super) struct Depth {
    values: Vec<f32>,
    pub summary: Value,
}

#[derive(Default, Serialize)]
pub(super) struct Delta {
    overlap_pixels: usize,
    union_pixels: usize,
    only_base_pixels: usize,
    only_other_pixels: usize,
    changed_overlap_pixels: usize,
    overlap_absolute_depth_mean: Option<f64>,
    overlap_absolute_depth_max: Option<f64>,
}

impl Delta {
    pub fn changed(&self) -> bool {
        self.only_base_pixels != 0
            || self.only_other_pixels != 0
            || self.changed_overlap_pixels != 0
    }
}

impl Depth {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() == DEPTH_BYTES, "Incorrect depth buffer size");
        let values: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect();
        let mut hit = 0;
        let mut min = 1.0_f32;
        let mut max = 0.0_f32;
        let mut bounds = [DIM, DIM, 0, 0];
        for (i, &value) in values.iter().enumerate() {
            ensure!(
                (0.0..=1.0).contains(&value),
                "Invalid D32 value at pixel {i}"
            );
            if value < 1.0 {
                hit += 1;
                min = min.min(value);
                max = max.max(value);
                let x = i as u32 % DIM;
                let y = i as u32 / DIM;
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x),
                    bounds[3].max(y),
                ];
            }
        }
        ensure!(hit != 0, "Shadow pass produced zero depth hits");
        let summary = json!({
            "sha256":hash(bytes),"hit_pixels":hit,"hit_fraction":hit as f64 / values.len() as f64,
            "hit_bounds_inclusive":bounds,"hit_depth_min":min,"hit_depth_max":max,
        });
        Ok(Self { values, summary })
    }

    pub fn delta(&self, other: &Self) -> Delta {
        let mut delta = Delta::default();
        let mut sum = 0.0;
        let mut max = 0.0_f64;
        for (&a, &b) in self.values.iter().zip(&other.values) {
            match (a < 1.0, b < 1.0) {
                (true, true) => {
                    let error = (f64::from(b) - f64::from(a)).abs();
                    sum += error;
                    max = max.max(error);
                    delta.changed_overlap_pixels += usize::from(error != 0.0);
                    delta.overlap_pixels += 1;
                }
                (true, false) => delta.only_base_pixels += 1,
                (false, true) => delta.only_other_pixels += 1,
                (false, false) => (),
            }
        }
        delta.union_pixels =
            delta.overlap_pixels + delta.only_base_pixels + delta.only_other_pixels;
        if delta.overlap_pixels != 0 {
            delta.overlap_absolute_depth_mean = Some(sum / delta.overlap_pixels as f64);
            delta.overlap_absolute_depth_max = Some(max);
        }
        delta
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(values: [f32; 3]) -> Vec<u8> {
        values
            .into_iter()
            .chain(std::iter::repeat_n(1.0, DEPTH_BYTES / 4 - 3))
            .flat_map(f32::to_le_bytes)
            .collect()
    }
    #[test]
    fn separates_depth_movement_and_coverage() -> Result<()> {
        let a = Depth::read(&fixture([0.5, 0.75, 1.0]))?;
        let b = Depth::read(&fixture([0.25, 1.0, 0.8]))?;
        let d = a.delta(&b);
        assert_eq!(
            (
                d.overlap_pixels,
                d.union_pixels,
                d.only_base_pixels,
                d.only_other_pixels
            ),
            (1, 3, 1, 1)
        );
        assert_eq!(d.overlap_absolute_depth_mean, Some(0.25));
        assert_eq!(d.overlap_absolute_depth_max, Some(0.25));
        assert!(d.changed());
        assert!(!a.delta(&a).changed());
        assert!(Depth::read(&fixture([1.0; 3])).is_err());
        assert!(Depth::read(&fixture([0.2, f32::NAN, 1.0])).is_err());
        Ok(())
    }
}
