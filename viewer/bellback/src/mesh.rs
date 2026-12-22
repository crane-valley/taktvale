use crate::{math::V, particles::Source, rig::Draw, wind::Gust};

#[path = "../../src/expedition/mesh_geometry.rs"]
mod geometry;
pub use geometry::*;

#[derive(Default)]
pub struct Mesh {
    pub data: Vec<u8>,
    pub draws: Vec<Draw>,
    pub sources: Vec<Source>,
    pub gusts: Vec<Gust>,
    pub lights: Vec<Lamp>,
    pub feet: Vec<(V, f32)>,
}

impl Mesh {
    pub fn count(&self) -> u32 {
        (self.data.len() / 40) as u32
    }
}
