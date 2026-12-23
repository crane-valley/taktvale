//! Shared packed mesh and joint records for the stage and expedition shaders.
use crate::{parts, vector::V};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

pub const TILE: u32 = 128;
pub const RECORD: usize = 112;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub part: &'static str,
    pub at: V,
    pub basis: [V; 3],
    pub bend: V,
    pub floor: Option<f32>,
    pub colours: [u32; 4],
}

#[derive(Default)]
pub struct Book {
    pub bytes: Vec<u8>,
    pub(crate) ranges: BTreeMap<&'static str, (u32, u32)>,
}

impl Book {
    pub fn add_with(&mut self, data: &'static [u8], prepare: impl Fn(&mut [u8; 16])) -> Result<()> {
        for p in parts::unpack(data)? {
            let base = (self.bytes.len() / 4) as u32;
            self.bytes.extend_from_slice(p.points.as_flattened());
            for point in self.bytes[base as usize * 4..].as_chunks_mut::<16>().0 {
                prepare(point);
            }
            let first = (self.bytes.len() / 4) as u32;
            for &pair in p.indices {
                let address = base + 4 * u32::from(u16::from_le_bytes(pair));
                self.bytes.extend(address.to_le_bytes());
            }
            ensure!(
                self.ranges
                    .insert(p.name, (first, p.indices.len() as u32))
                    .is_none(),
                "Duplicate part"
            );
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Batch {
    pub poses: Vec<u8>,
    pub tiles: Vec<u8>,
    pub vertices: u32,
}
impl Batch {
    pub fn assemble(
        ranges: &BTreeMap<&'static str, (u32, u32)>,
        joints: impl ExactSizeIterator<Item = Joint>,
        first_vertex: u32,
    ) -> Result<Self> {
        let mut batch = Self {
            vertices: first_vertex,
            ..Self::default()
        };
        let count = joints.len();
        batch.poses.reserve(count * RECORD);
        for (i, p) in joints.enumerate() {
            let &(first, count) = ranges
                .get(p.part)
                .with_context(|| format!("Missing character part {}", p.part))?;
            for n in [first, batch.vertices, count, (batch.tiles.len() / 4) as u32] {
                batch.poses.extend(n.to_le_bytes());
            }
            let mut vector = |v: V, w: f32| {
                for x in [v.0, v.1, v.2, w] {
                    batch.poses.extend(x.to_le_bytes());
                }
            };
            // The two spare lanes keep the 112-byte record unchanged for
            // ordinary poses. The mantle can constrain its entire bent sheet.
            vector(p.at, if p.floor.is_some() { 1. } else { 0. });
            for axis in p.basis {
                let length = axis.dot(axis);
                ensure!(
                    length > 1e-9 && length.is_finite(),
                    "Degenerate pose in {}",
                    p.part
                );
                vector(axis, 1. / length);
            }
            vector(p.bend, p.floor.unwrap_or_default());
            for v in p.colours {
                batch.poses.extend(v.to_le_bytes());
            }
            for _ in 0..count.div_ceil(TILE) {
                batch.tiles.extend((i as u32).to_le_bytes());
            }
            batch.vertices = batch
                .vertices
                .checked_add(count)
                .context("Too many character vertices")?;
        }
        debug_assert_eq!(batch.poses.len(), RECORD * count);
        Ok(batch)
    }
}
