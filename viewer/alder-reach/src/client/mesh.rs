use crate::{grove::Grade, math::V, particles::Source, rig::Draw, wind::Gust};
use std::sync::Arc;

#[path = "../../../presentation/src/mesh/geometry.rs"]
mod geometry;
pub use geometry::*;

#[derive(Default)]
pub struct Mesh {
    pub data: Vec<u8>,
    pub retained: Option<Arc<Vec<u8>>>,
    pub draws: Vec<Draw>,
    pub sources: Vec<Source>,
    pub gusts: Vec<Gust>,
    pub lights: Vec<Lamp>,
    pub feet: Vec<(V, f32)>,
    pub cutaway: bool,
}

impl Mesh {
    pub fn count(&self) -> u32 {
        (self.data.len() / 40) as u32
    }
    pub fn patch(&mut self, _error: f32, emit: impl FnOnce(&mut Self, Grade)) {
        emit(self, Grade::Native)
    }
}
