use crate::{
    archive::{Group, STRIDE},
    vector::{V, X, Y},
    write::Writer,
};
use anyhow::{Result, ensure};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct Vertex {
    pub p: V,
    pub n: V,
    pub uv: [f32; 2],
    pub pivot: V,
    pub bend: f32,
}
impl Vertex {
    pub fn new(p: V, n: V, uv: [f32; 2]) -> Self {
        Self {
            p,
            n,
            uv,
            pivot: V::default(),
            bend: 0.,
        }
    }
    fn pack(&self, t: V, b: V, bytes: &mut Vec<u8>) {
        let n = self.n.unit();
        let ortho = t - n * t.dot(n);
        let tangent = if ortho.length() > 0.00001 {
            ortho.unit()
        } else {
            n.cross(if n.1.abs() > 0.9 { X } else { Y }).unit()
        };
        let sign = if n.cross(tangent).dot(b) < 0. {
            -127i8
        } else {
            127
        };
        let pack = |v: V| v.array().map(|c| (c * 127.).round() as i8 as u8);
        for c in self.p.array() {
            bytes.extend(c.to_le_bytes());
        }
        bytes.extend(pack(n));
        bytes.push(sign as u8);
        bytes.extend(pack(tangent));
        bytes.push(0);
        for c in self.uv {
            bytes.extend(c.to_le_bytes());
        }
        for c in self.pivot.array() {
            bytes.extend(((c * 1024.).round() as i16).to_le_bytes());
        }
        bytes.extend(((self.bend * 32767.).round() as i16).to_le_bytes());
    }
}
#[derive(Clone)]
pub struct Part {
    pub key: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
impl Part {
    pub fn empty(name: &str) -> Self {
        Self {
            key: name.into(),
            vertices: vec![],
            indices: vec![],
        }
    }
    pub fn unwrap_seam(&mut self) {
        let mut copied = HashMap::new();
        for tri in self.indices.as_chunks_mut::<3>().0 {
            let [u, v, w] = tri.map(|i| self.vertices[i as usize].uv[0]);
            if u.max(v).max(w) - u.min(v).min(w) > 0.5 {
                for i in tri {
                    let mut q = self.vertices[*i as usize];
                    if q.uv[0] < 0. {
                        q.uv[0] += 1.;
                        *i = *copied.entry(*i).or_insert_with(|| {
                            self.vertices.push(q);
                            self.vertices.len() as u32 - 1
                        });
                    }
                }
            }
        }
    }
    pub fn quad(&mut self, points: [Vertex; 4]) {
        let base = self.vertices.len() as u32;
        self.vertices.extend(points);
        self.indices.extend([0, 1, 2, 2, 1, 3].map(|i| base + i));
    }
    fn pack(&self, dst: &mut Vec<u8>) -> Group {
        let mut tangents = vec![(V::default(), V::default()); self.vertices.len()];
        for tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| self.vertices[i as usize]);
            let uv = |v: Vertex| [v.uv[0] - a.uv[0], v.uv[1] - a.uv[1]];
            let [u, v] = uv(b);
            let [s, t] = uv(c);
            let det = u * t - v * s;
            if det.abs() < 1e-12 {
                continue;
            }
            let e = b.p - a.p;
            let f = c.p - a.p;
            let dir = (e * t - f * v).unit() * det.signum();
            let bitangent = (f * u - e * s).unit() * det.signum();
            for &i in tri {
                let (x, y) = &mut tangents[i as usize];
                *x = *x + dir;
                *y = *y + bitangent;
            }
        }
        let start = dst.len();
        for (v, (t, b)) in self.vertices.iter().zip(tangents) {
            v.pack(t, b, dst);
        }
        assert_eq!(dst.len() - start, self.vertices.len() * STRIDE);
        for i in &self.indices {
            dst.extend(i.to_le_bytes());
        }
        Group {
            material: self.key.clone(),
            vertices: self.vertices.len() as u32,
            indices: self.indices.len() as u32,
        }
    }
    pub fn cluster(&self, edge: f32) -> Part {
        // Merge positions across texture seams but retain separate vertices for disjoint charts.
        let mut buckets = HashMap::new();
        let mut charts = HashMap::new();
        let mut verts: Vec<Vertex> = vec![];
        let mut map = Vec::with_capacity(self.vertices.len());
        for &v in &self.vertices {
            let key = v.p.array().map(|p| (p / edge).round() as i32);
            let pos = *buckets.entry(key).or_insert(v.p);
            let uv = v.uv.map(|u| (u * 6.).floor() as i32);
            let id = *charts.entry((key, uv)).or_insert_with(|| {
                verts.push(Vertex { p: pos, ..v });
                verts.len() as u32 - 1
            });
            map.push(id);
        }
        let mut ids = Vec::new();
        for tri in self.indices.as_chunks::<3>().0 {
            let remap = tri.map(|i| map[i as usize]);
            let [a, b, c] = remap.map(|j| verts[j as usize].p);
            if a != b && b != c && c != a {
                ids.extend(remap);
            }
        }
        let mut result = Self::empty(&self.key);
        let mut reorder = vec![u32::MAX; verts.len()];
        for i in ids {
            let v = &mut reorder[i as usize];
            if *v == u32::MAX {
                *v = result.vertices.len() as u32;
                result.vertices.push(verts[i as usize]);
            }
            result.indices.push(*v);
        }
        result
    }
}
pub fn bounds(parts: &[Part]) -> [[f32; 3]; 2] {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in parts.iter().flat_map(|p| &p.vertices) {
        for (i, x) in v.p.array().into_iter().enumerate() {
            lo[i] = lo[i].min(x);
            hi[i] = hi[i].max(x);
        }
    }
    [lo, hi]
}
pub fn save(out: &mut Writer, key: &str, parts: &[Part]) -> Result<()> {
    let mut data = Vec::new();
    let groups: Vec<_> = parts
        .iter()
        .filter(|p| !p.indices.is_empty())
        .map(|p| p.pack(&mut data))
        .collect();
    ensure!(!groups.is_empty(), "Missing geometry for {key}");
    out.mesh(key, bounds(parts), groups, &data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_quad_encodes_a_stable_tangent_and_split_uv_seam() {
        let mut part = Part::empty("test");
        let z = X.cross(Y);
        part.quad(
            [(0., 0.), (1., 0.), (0., 1.), (1., 1.)]
                .map(|(x, y)| Vertex::new(X * x + Y * y, z, [x, y])),
        );
        let mut data = vec![];
        let group = part.pack(&mut data);
        assert_eq!(data.len(), group.bytes());
        assert_eq!(&data[12..20], &[0, 0, 127, 127, 127, 0, 0, 0]);
        for v in &mut part.vertices {
            v.uv[0] = if v.p.0 == 0. { 0.49 } else { -0.49 };
        }
        part.unwrap_seam();
        for &i in &part.indices {
            assert!((part.vertices[i as usize].uv[0] - 0.5).abs() < 0.02);
        }
        assert_eq!(part.cluster(0.5).indices.len(), 6);
    }
}
