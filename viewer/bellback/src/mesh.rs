use crate::{
    math::{Lens, V},
    particles::Source,
    rig::Draw,
    wind::Gust,
};

#[path = "../../src/expedition/mesh_geometry.rs"]
mod geometry;
pub use geometry::*;

#[derive(Default)]
pub struct Mesh {
    pub data: Vec<u8>,
    pub puffs: Vec<Puff>,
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

pub struct Puff {
    pub center: V,
    pub width: f32,
    pub height: f32,
    pub tint: V,
    pub opacity: f32,
    pub phase: f32,
}

/// Submit the entire translucent layer back-to-front, including overlapping emitters.
pub fn billboards(puffs: &mut [Puff], lens: Lens) -> Vec<u8> {
    let depth = |p: &Puff| lens.forward.dot(p.center - lens.eye);
    puffs.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
    let mut stream = Mesh::default();
    stream.data.reserve(puffs.len() * 6 * 40);
    for puff in puffs {
        for (x, y) in [
            (-1., -1.),
            (-1., 1.),
            (1., -1.),
            (1., -1.),
            (-1., 1.),
            (1., 1.),
        ] {
            let p = puff.center + lens.right * (puff.width * x) + lens.up * (puff.height * y);
            stream.vertex(p, V(x, y, puff.phase), puff.tint, puff.opacity);
        }
    }
    stream.data
}
