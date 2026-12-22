use crate::{math::*, mesh::Mesh, parts};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

pub const SOURCE: &str = include_str!("../rig.wgsl");
pub(super) const WARDEN: &[u8] = include_bytes!("../../../art/warden.tvr");
pub(super) const BELLBACK: &[u8] = include_bytes!("../../../art/bellback.tvr");
pub(super) const TILE: u32 = 128;
pub(super) const RECORD: usize = 112;

pub struct Draw {
    part: &'static str,
    at: V,
    basis: [V; 3],
    pub(super) bend: V,
    colours: [u32; 4],
}

impl Draw {
    pub fn new(part: &'static str, at: V, basis: [V; 3], colours: [u32; 3]) -> Self {
        Self {
            part,
            at,
            basis,
            bend: V::default(),
            colours: [0xffffff, colours[0], colours[1], colours[2]],
        }
    }
    pub fn flex(mut self, v: V) -> Self {
        self.bend = v;
        self
    }

    pub(crate) fn translate(&mut self, delta: V) {
        self.at = self.at + delta;
    }
    pub fn resize_about(&mut self, origin: V, scale: f32) {
        self.at = origin + (self.at - origin) * scale;
        self.basis = self.basis.map(|axis| axis * scale);
        self.bend = self.bend * scale;
    }

    pub(super) fn flow(&self, air: &crate::wind::Volume) -> V {
        let role = match self.part {
            "mantle" => 0.032,
            "mask" => 0.0058,
            "hat" => 0.019,
            _ => return self.bend,
        };
        let scale = self.basis[1].length();
        let side = self.basis[0].unit();
        let back = self.basis[2].unit();
        let v = air.velocity(self.at);
        let cross = v.dot(side);
        let along = v.dot(back);
        let lift = v.dot(Y);
        let movement = if self.part == "mantle" {
            side * cross
                + Y * (lift + 0.36 * cross.abs() + 0.26 * along.abs())
                + back * (along.max(-1.) + 0.29 * cross.abs())
        } else {
            side * cross + Y * lift + back * along
        };
        self.bend + movement * (role * scale / (1. + 0.003 * v.dot(v)).sqrt())
    }

    pub fn name(&self) -> &'static str {
        self.part
    }
    pub fn point(&self, local: V) -> V {
        self.at + self.basis[0] * local.0 + self.basis[1] * local.1 + self.basis[2] * local.2
    }
}

#[derive(Default)]
pub struct Book {
    pub bytes: Vec<u8>,
    pub(super) ranges: BTreeMap<&'static str, (u32, u32)>,
}
impl Book {
    pub fn new() -> Result<Self> {
        let mut book = Self::default();
        book.add(WARDEN)?;
        book.add(BELLBACK)?;
        Ok(book)
    }

    pub(super) fn add(&mut self, data: &'static [u8]) -> Result<()> {
        for p in parts::unpack(data)? {
            let base = (self.bytes.len() / 4) as u32;
            self.bytes.extend_from_slice(p.points.as_flattened());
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
    pub(super) fn build(
        ranges: &BTreeMap<&'static str, (u32, u32)>,
        m: &Mesh,
        air: &crate::wind::Volume,
        first_vertex: u32,
    ) -> Result<Self> {
        let mut batch = Self {
            vertices: first_vertex,
            ..Self::default()
        };
        for (i, p) in m.draws.iter().enumerate() {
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
            vector(p.at, 0.);
            for axis in p.basis {
                let length = axis.dot(axis);
                ensure!(
                    length > 1e-9 && length.is_finite(),
                    "Degenerate pose in {}",
                    p.part
                );
                vector(axis, 1. / length);
            }
            vector(p.flow(air), 0.);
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
        debug_assert_eq!(batch.poses.len(), RECORD * m.draws.len());
        Ok(batch)
    }
}
