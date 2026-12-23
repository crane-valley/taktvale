//! Line tests on the CPU mesh, grouped by nearby triangles in generation order.
use super::{Layer, Lens, Mesh, V};
use serde::Serialize;

const STRIDE: usize = 40;
const TRIANGLE: usize = 3 * STRIDE;
const BLOCK: usize = 48 * TRIANGLE;

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Hit {
    pub layer: Layer,
    pub distance_m: f32,
    pub point_m: [f32; 3],
}

struct Ray {
    eye: V,
    unit: V,
    inv: [f32; 3],
    near: f32,
    far: f32,
    hit: Option<Hit>,
}

impl Ray {
    fn new(lens: Lens, to: V) -> Self {
        let d = to - lens.eye;
        let unit = d.unit();
        Self {
            eye: lens.eye,
            unit,
            inv: unit.array().map(|v| v.recip()),
            near: Lens::NEAR / unit.dot(lens.forward),
            far: d.length() - 0.025,
            hit: None,
        }
    }

    fn visit(&mut self, layer: Layer, tri: &[u8]) {
        let a = vertex(tri);
        let ab = vertex(&tri[STRIDE..]) - a;
        let ac = vertex(&tri[STRIDE * 2..]) - a;
        let p = self.unit.cross(ac);
        let det = ab.dot(p);
        if det.abs() < 1e-8 {
            return;
        }
        let t = self.eye - a;
        let u = t.dot(p) / det;
        if !(0.0..=1.0).contains(&u) {
            return;
        }
        let q = t.cross(ab);
        let v = self.unit.dot(q) / det;
        if v < 0. || u + v > 1. {
            return;
        }
        let distance_m = ac.dot(q) / det;
        if distance_m >= self.near && distance_m < self.far {
            self.far = distance_m;
            self.hit = Some(Hit {
                layer,
                distance_m,
                point_m: (self.eye + self.unit * distance_m).array(),
            });
        }
    }
}

fn scalar(b: &[u8]) -> f32 {
    f32::from_ne_bytes(b[..4].try_into().unwrap())
}

fn vertex(b: &[u8]) -> V {
    V(scalar(b), scalar(&b[4..]), scalar(&b[8..]))
}

struct Block {
    layer: Layer,
    rows: std::ops::Range<usize>,
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Block {
    fn overlaps(&self, ray: &Ray) -> bool {
        let (mut near, mut far) = (ray.near, ray.far);
        for (i, eye) in ray.eye.array().into_iter().enumerate() {
            let (low, high) = (self.lo[i], self.hi[i]);
            let inv = ray.inv[i];
            if inv.is_finite() {
                let a = (low - eye) * inv;
                let b = (high - eye) * inv;
                near = near.max(a.min(b));
                far = far.min(a.max(b));
                if far < near {
                    return false;
                }
            } else if eye < low || eye > high {
                return false;
            }
        }
        true
    }
}

pub(super) struct Index {
    blocks: Vec<Block>,
    pub triangles: usize,
}

impl Index {
    pub fn new(data: &[u8], groups: impl IntoIterator<Item = (Layer, u32)>) -> Self {
        let mut blocks = Vec::new();
        let mut begin = 0;
        for (layer, count) in groups {
            let end = count as usize * STRIDE;
            debug_assert!(end.is_multiple_of(TRIANGLE));
            for part in data[begin..end].chunks(BLOCK) {
                let mut lo = [f32::INFINITY; 3];
                let mut hi = [f32::NEG_INFINITY; 3];
                for v in part.as_chunks::<STRIDE>().0 {
                    for (i, n) in vertex(v).array().into_iter().enumerate() {
                        lo[i] = lo[i].min(n - 0.001);
                        hi[i] = hi[i].max(n + 0.001);
                    }
                }
                let rows = begin..begin + part.len();
                begin = rows.end;
                blocks.push(Block {
                    layer,
                    rows,
                    lo,
                    hi,
                });
            }
        }
        Self {
            blocks,
            triangles: begin / TRIANGLE,
        }
    }

    fn visit(&self, data: &[u8], ray: &mut Ray, skip: Option<Layer>) {
        for block in &self.blocks {
            if Some(block.layer) == skip || !block.overlaps(ray) {
                continue;
            }
            for tri in data[block.rows.clone()].as_chunks::<TRIANGLE>().0 {
                // Guide lines and rings are overlays, not solid obstacles.
                if scalar(&tri[36..]) != taktvale_bellback::mesh::WIRE {
                    ray.visit(block.layer, tri);
                }
            }
        }
    }
}

pub(super) struct Scenery {
    pub mesh: Mesh,
    pub index: Index,
}

impl Scenery {
    pub fn hit(
        &self,
        live: Option<(&Index, &Mesh)>,
        camera: Lens,
        point: V,
        skip: Option<Layer>,
    ) -> Option<Hit> {
        let mut ray = Ray::new(camera, point);
        self.index.visit(&self.mesh.data, &mut ray, skip);
        if let Some((index, mesh)) = live {
            index.visit(&mesh.data, &mut ray, skip);
        }
        ray.hit
    }
}
