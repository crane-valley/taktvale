//! One range of query results per sample. Map the trace only after the last submission.
use anyhow::{Result, ensure};
use wgpu::*;

pub(super) const PASSES: [&str; 10] = [
    "particle_simulation",
    "near_shadow",
    "far_shadow",
    "local_shadows",
    "ground_bounce",
    "reflection",
    "main",
    "particle_draw",
    "scattering",
    "post",
];
pub(super) const COUNT: usize = PASSES.len() + 1;
const STRIDE: u64 = QUERY_RESOLVE_BUFFER_ALIGNMENT;
const SIZE: u64 = (COUNT as u64) * 8;
const _: () = assert!(STRIDE >= SIZE);
pub(crate) struct Clocks {
    set: QuerySet,
    values: Buffer,
    period: f32,
}
pub(crate) fn stamp(cmd: &mut CommandEncoder, clocks: Option<&Clocks>, index: u32) {
    if let Some(c) = clocks {
        cmd.write_timestamp(&c.set, index);
    }
}
pub(crate) fn supported(features: Features) -> Features {
    let flags = Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    if features.contains(flags) {
        flags
    } else {
        Features::empty()
    }
}
impl Clocks {
    pub(super) fn new(device: &Device, queue: &Queue, frames: u32) -> Option<Self> {
        if supported(device.features()).is_empty() {
            return None;
        }
        let period = queue.get_timestamp_period();
        if !period.is_finite() || period <= 0. {
            return None;
        }
        let set = device.create_query_set(&QuerySetDescriptor {
            label: Some("Forest pass times"),
            ty: QueryType::Timestamp,
            count: COUNT as u32,
        });
        let values = device.create_buffer(&BufferDescriptor {
            label: Some("Forest timing ranges"),
            size: u64::from(frames) * STRIDE,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Some(Self {
            set,
            values,
            period,
        })
    }
    pub(super) fn period(&self) -> f32 {
        self.period
    }
    pub(super) fn resolve(&self, cmd: &mut CommandEncoder, row: usize) {
        cmd.resolve_query_set(
            &self.set,
            0..COUNT as u32,
            &self.values,
            row as u64 * STRIDE,
        );
    }
    pub(super) fn read(
        &self,
        device: &Device,
        queue: &Queue,
        frames: usize,
    ) -> Result<Vec<Option<[u64; COUNT]>>> {
        let size = frames as u64 * STRIDE;
        ensure!(
            size > 0 && size <= self.values.size(),
            "Invalid number of timing rows"
        );
        let result = device.create_buffer(&BufferDescriptor {
            label: Some("Read completed times"),
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut cmd = device.create_command_encoder(&Default::default());
        cmd.copy_buffer_to_buffer(&self.values, 0, &result, 0, size);
        let submitted = queue.submit([cmd.finish()]);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        result.slice(..).map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(PollType::wait_for(submitted))?;
        rx.recv()??;
        let rows = result
            .slice(..)
            .get_mapped_range()
            .as_chunks::<{ STRIDE as usize }>()
            .0
            .iter()
            .map(|row| decode(row, self.period))
            .collect();
        result.unmap();
        Ok(rows)
    }
}

fn decode(row: &[u8], period: f32) -> Option<[u64; COUNT]> {
    let mut values = [0u64; COUNT];
    for (i, bytes) in row
        .get(..SIZE as usize)?
        .as_chunks::<8>()
        .0
        .iter()
        .enumerate()
    {
        values[i] = u64::from_le_bytes(*bytes);
    }
    let ns = |a: u64, b: u64| {
        let dt = b.checked_sub(a)? as f64 * f64::from(period);
        (dt.is_finite() && dt >= 0. && dt < u64::MAX as f64).then(|| dt.round() as u64)
    };
    let mut result = [0u64; COUNT];
    for i in 0..PASSES.len() {
        result[i] = ns(values[i], values[i + 1])?;
    }
    result[COUNT - 1] = ns(values[0], values[COUNT - 1])?;
    (result[COUNT - 1] > 0).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_differences_precede_period_scaling_and_ignore_padding() {
        let mut raw = [0xff; STRIDE as usize];
        for (i, v) in raw[..SIZE as usize].chunks_mut(8).enumerate() {
            v.copy_from_slice(&(u64::MAX - 2000 + 4 * i as u64).to_le_bytes());
        }
        let values = decode(&raw, 1.5).unwrap();
        assert_eq!(values[..PASSES.len()], [6; PASSES.len()]);
        assert_eq!(values[COUNT - 1], 6 * PASSES.len() as u64);
        assert!(decode(&raw, f32::NAN).is_none());
        assert!(decode(&raw[..8], 1.).is_none());
        assert!(decode(&[0; STRIDE as usize], 1.).is_none());
        raw[32..40].fill(0);
        assert!(decode(&raw, 1.).is_none());
    }
    #[test]
    fn incomplete_timestamp_features_keep_the_cpu_path() {
        assert!(supported(Features::TIMESTAMP_QUERY).is_empty());
        assert!(supported(Features::empty()).is_empty());
        assert!(!supported(Features::all()).is_empty());
    }
}
