use crate::{math::*, mesh::Mesh};
use anyhow::Result;
use std::collections::BTreeMap;

pub const SOURCE: &str = include_str!("../rig.wgsl");
pub(super) const WARDEN: &[u8] = include_bytes!("../../../art/warden.tvr");
pub(super) const BELLBACK: &[u8] = include_bytes!("../../../art/bellback.tvr");
#[path = "../../rig_data.rs"]
pub(super) mod data;
pub use data::{Batch, Book};

#[derive(Clone, Copy)]
pub struct Draw {
    part: &'static str,
    pub(super) at: V,
    pub(super) basis: [V; 3],
    pub(super) floor: Option<f32>,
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
            floor: None,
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
        if self.floor.is_some() {
            return self.bend;
        }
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

impl Book {
    pub fn new() -> Result<Self> {
        let mut book = Self::default();
        book.add(WARDEN)?;
        book.add(BELLBACK)?;
        Ok(book)
    }

    pub(super) fn add(&mut self, data: &'static [u8]) -> Result<()> {
        self.add_with(data, |_| {})
    }
}
impl Batch {
    pub(super) fn build(
        ranges: &BTreeMap<&'static str, (u32, u32)>,
        m: &Mesh,
        air: &crate::wind::Volume,
        first_vertex: u32,
    ) -> Result<Self> {
        let joints = m.draws.iter().map(|p| data::Joint {
            part: p.part,
            at: p.at,
            basis: p.basis,
            bend: p.flow(air),
            floor: p.floor,
            colours: p.colours,
        });
        Self::assemble(ranges, joints, first_vertex)
    }
}
