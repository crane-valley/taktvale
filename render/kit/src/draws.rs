use crate::mesh::MeshBank;
use std::ops::Range;
use taktvale_gpu::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Draw {
    mesh: u32,
    first: u32,
    count: u32,
}

#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Batch(Range<usize>);

#[derive(Default)]
pub struct Draws {
    ids: Vec<u32>,
    draws: Vec<Draw>,
    capacity: usize,
    pub dropped: usize,
}

impl Draws {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            ..Self::default()
        }
    }
    pub fn clear(&mut self) {
        self.ids.clear();
        self.draws.clear();
        self.dropped = 0
    }
    pub fn gather(&mut self, instances: impl Iterator<Item = (usize, u32)>) -> Batch {
        let from = self.draws.len();
        for (mesh, id) in instances {
            if self.ids.len() == self.capacity {
                self.dropped += 1;
                continue;
            }
            match self.draws[from..].last_mut() {
                Some(d) if d.mesh == mesh as u32 => d.count += 1,
                _ => self.draws.push(Draw {
                    mesh: mesh as u32,
                    first: self.ids.len() as u32,
                    count: 1,
                }),
            }
            self.ids.push(id)
        }
        Batch(from..self.draws.len())
    }
    pub fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.ids)
    }
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    pub fn any(&self, batch: &Batch, bank: &MeshBank, part: usize) -> bool {
        self.draws[batch.0.clone()]
            .iter()
            .any(|d| !bank.meshes[d.mesh as usize].parts[part].is_empty())
    }
    /// Draws one part of every mesh of one geometry, with the instance numbers
    /// in stream 1. `begin` binds the pipeline and what it needs. Nothing is
    /// bound when there is nothing to draw.
    pub fn record<R: Raster>(
        &self,
        raster: &mut R,
        batch: &Batch,
        bank: &MeshBank,
        (geometry, part): (usize, usize),
        ids: Buffer,
        begin: impl FnOnce(&mut R),
    ) {
        let mut begin = Some(begin);
        for d in &self.draws[batch.0.clone()] {
            let mesh = &bank.meshes[d.mesh as usize];
            if mesh.geometry != geometry || mesh.parts[part].is_empty() {
                continue;
            }
            if let Some(begin) = begin.take() {
                begin(raster);
                bank.bind(raster, geometry);
                raster.vertices(1, ids, 0)
            }
            raster.draw_indexed(mesh.parts[part].clone(), 0, d.first..d.first + d.count)
        }
    }
}
