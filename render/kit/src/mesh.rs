use crate::{content, view::Point};
use std::ops::Range;
use taktvale_gpu::*;

#[derive(Clone, Default, Debug)]
pub struct Geometry {
    pub stride: u32,
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mesh {
    pub geometry: usize,
    pub parts: Vec<Range<u32>>,
    pub low: Point,
    pub high: Point,
}

impl Mesh {
    pub fn centre(&self) -> Point {
        std::array::from_fn(|i| (self.low[i] + self.high[i]) * 0.5)
    }
    pub fn radius(&self) -> f32 {
        let d = crate::view::sub(self.high, self.low);
        crate::view::dot(d, d).sqrt() * 0.5
    }
}

pub struct MeshBank {
    pub meshes: Vec<Mesh>,
    buffers: Vec<[Buffer; 2]>,
}

pub struct NewBank(Vec<[NewBuffer; 2]>);

impl NewBank {
    pub fn load(loader: &mut impl Loader, geometries: &[Geometry]) -> Result<Self> {
        let mut made = vec![];
        for g in geometries {
            let vertices = content::buffer(
                loader,
                "vertices",
                BufferUse::VERTEX,
                Access::VERTEX,
                &g.vertices,
            )?;
            let indices: &[u8] = bytemuck::cast_slice(&g.indices);
            made.push([
                vertices,
                content::buffer(loader, "indices", BufferUse::INDEX, Access::INDEX, indices)?,
            ])
        }
        Ok(Self(made))
    }
    pub fn adopt(self, adopted: &Adopted, meshes: Vec<Mesh>) -> MeshBank {
        MeshBank {
            meshes,
            buffers: self
                .0
                .iter()
                .map(|b| b.map(|b| adopted.buffers[b.0]))
                .collect(),
        }
    }
}

impl MeshBank {
    pub fn bind(&self, raster: &mut impl Raster, geometry: usize) {
        let [vertices, indices] = self.buffers[geometry];
        raster.vertices(0, vertices, 0);
        raster.indices(indices, 0, IndexFormat::U32)
    }
}
