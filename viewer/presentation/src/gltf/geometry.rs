use super::{
    Affine, Pose, V, VERTEX,
    data::{Accessor, BYTE, Data, FLOAT, SHORT, default_num, fields, id, list, one},
    material::Material,
    transform::vector,
};
use anyhow::{Context, Result, ensure};

pub(super) struct Primitive {
    material: Material,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

struct Vertex {
    position: V,
    normal: V,
    uv: [f32; 2],
    joints: [u16; 4],
    weights: [f32; 4],
}

fn influences(
    joints: &Accessor<'_>,
    weights: &Accessor<'_>,
    i: usize,
    count: usize,
) -> Result<([u16; 4], [f32; 4])> {
    let ids = joints.integers::<4>(i)?;
    // A single missing UNORM16 unit is smaller than the float tolerance.
    let tolerance = if weights.normalized { 5e-7 } else { 0.0001 };
    let weights = weights.values::<4>(i)?;
    let sum = weights.iter().sum::<f32>();
    ensure!((sum - 1.).abs() <= tolerance, "Weights do not sum to one");
    for (k, &w) in weights.iter().enumerate() {
        ensure!(
            (0.0..=1.).contains(&w) && (ids[k] as usize) < count,
            "Invalid skin influence"
        );
        ensure!(
            w == 0. || (0..k).all(|j| weights[j] == 0. || ids[j] != ids[k]),
            "Repeated active joint"
        );
    }
    Ok((ids.map(|id| id as u16), weights.map(|w| w / sum)))
}

pub(super) fn read(
    data: &Data<'_>,
    materials: &[Material],
    joint_count: usize,
) -> Result<Vec<Primitive>> {
    let mesh = one(&data.root, "meshes")?;
    fields(mesh, &["primitives"])?;
    let mut remaining = 262_144usize;
    let mut corners = 786_432usize;
    let mut parts = Vec::new();
    for p in list(mesh, "primitives", 128)? {
        fields(p, &["attributes", "material", "indices", "mode"])?;
        ensure!(default_num(p, "mode", 4)? == 4, "Expected a triangle list");
        let material = materials[id(&p["material"], materials.len())?];
        let a = &p["attributes"];
        fields(
            a,
            &["POSITION", "NORMAL", "TEXCOORD_0", "JOINTS_0", "WEIGHTS_0"],
        )?;
        let positions = data.accessor(&a["POSITION"])?;
        let count = positions.count;
        remaining = remaining
            .checked_sub(count)
            .context("Model vertex budget exceeded")?;
        let normals = data.accessor(&a["NORMAL"])?;
        let uv = data.accessor(&a["TEXCOORD_0"])?;
        for attribute in [positions, normals, uv] {
            attribute.attribute(count)?;
        }
        ensure!(
            positions.component == FLOAT && normals.component == FLOAT,
            "Expected float positions and normals"
        );
        let skin = if joint_count == 0 {
            ensure!(
                a.get("JOINTS_0").is_none() && a.get("WEIGHTS_0").is_none(),
                "Skin attributes on a static mesh"
            );
            None
        } else {
            let joints = data.accessor(&a["JOINTS_0"])?;
            let weights = data.accessor(&a["WEIGHTS_0"])?;
            joints.attribute(count)?;
            weights.attribute(count)?;
            ensure!(
                matches!(joints.component, BYTE | SHORT),
                "Invalid joint components"
            );
            Some((joints, weights))
        };
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut vertices = Vec::with_capacity(count);
        for i in 0..count {
            let position = positions.values::<3>(i)?;
            for k in 0..3 {
                min[k] = min[k].min(position[k]);
                max[k] = max[k].max(position[k]);
            }
            let normal = vector(normals.values(i)?);
            ensure!(
                (normal.length() - 1.).abs() < 0.001,
                "Invalid vertex normal"
            );
            let (joints, weights) = match skin {
                Some((ids, w)) => influences(ids, w, i, joint_count)?,
                None => ([0; 4], [1., 0., 0., 0.]),
            };
            vertices.push(Vertex {
                position: vector(position),
                normal,
                uv: uv.values(i)?,
                joints,
                weights,
            });
        }
        ensure!(
            data.bounds(&a["POSITION"])? == (min, max),
            "Wrong position bounds"
        );
        let indices = if let Some(v) = p.get("indices") {
            let indices = data.accessor(v)?;
            indices.indices()?;
            corners = corners
                .checked_sub(indices.count)
                .context("Triangle budget exceeded")?;
            let restart = match indices.component {
                BYTE => 255,
                SHORT => 65535,
                _ => u32::MAX,
            };
            let mut values = Vec::with_capacity(indices.count);
            for i in 0..indices.count {
                let [n] = indices.integers(i)?;
                ensure!(
                    n != restart && (n as usize) < count,
                    "Invalid triangle index"
                );
                values.push(n);
            }
            values
        } else {
            corners = corners
                .checked_sub(count)
                .context("Triangle budget exceeded")?;
            (0..count as u32).collect()
        };
        ensure!(indices.len().is_multiple_of(3), "Incomplete triangle list");
        parts.push(Primitive {
            material,
            vertices,
            indices,
        });
    }
    ensure!(!parts.is_empty(), "Mesh has no primitives");
    Ok(parts)
}

impl Vertex {
    fn skin(&self, palette: &[Affine]) -> Result<([u8; VERTEX], bool)> {
        let mut transform = Affine([V::default(); 4]);
        let mut strongest = (0., 0);
        for (&joint, &weight) in self.joints.iter().zip(&self.weights) {
            if weight > strongest.0 {
                strongest = (weight, joint as usize);
            }
            if weight != 0. {
                for (column, basis) in transform.0.iter_mut().zip(palette[joint as usize].0) {
                    *column = *column + basis * weight;
                }
            }
        }
        let position = transform.point(self.position).array();
        ensure!(
            position.iter().all(|v| v.is_finite()),
            "Non-finite skinned position"
        );
        let (normal, mirror) = transform.normal(self.normal, palette[strongest.1])?;
        let mut vertex = [0; VERTEX];
        for (word, value) in vertex
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(position.into_iter().chain(normal.array()).chain(self.uv))
        {
            word.copy_from_slice(&value.to_le_bytes());
        }
        Ok((vertex, mirror))
    }
}

impl Primitive {
    pub fn skin(&self, out: &mut Pose) -> Result<()> {
        out.vertices.clear();
        out.vertices.reserve(self.vertices.len());
        for vertex in &self.vertices {
            out.vertices.push(vertex.skin(&out.palette)?);
        }
        let start = out.stream.len();
        out.stream.reserve(VERTEX * self.indices.len());
        for &[a, b, c] in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = [a, b, c].map(|i| &out.vertices[i as usize]);
            ensure!(
                a.1 == b.1 && a.1 == c.1,
                "Inconsistent skin orientation within a triangle"
            );
            for vertex in if a.1 { [a, c, b] } else { [a, b, c] } {
                out.stream.extend_from_slice(&vertex.0);
            }
        }
        out.parts.push((start..out.stream.len(), self.material));
        Ok(())
    }
}
