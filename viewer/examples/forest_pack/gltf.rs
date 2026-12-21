//! Read just the pinned y-up static primitive layouts. Keep each display variant in model space.
use crate::{
    mesh::{Part, Vertex},
    sources::Sources,
    vector::V,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;

pub struct Model {
    doc: Value,
    data: Vec<u8>,
}
fn index(value: &Value) -> Result<usize> {
    Ok(value
        .as_u64()
        .context("Expected an unsigned integer")?
        .try_into()?)
}
fn vector<const N: usize>(data: &[u8]) -> [f32; N] {
    std::array::from_fn(|i| f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap()))
}
fn xyz(data: &[u8]) -> V {
    let [x, y, z] = vector(data);
    V(x, y, z)
}

impl Model {
    pub fn open(src: &Sources, id: &str, count: usize) -> Result<Self> {
        let doc: Value = serde_json::from_slice(&src.read(id, "model.gltf")?)?;
        let name = format!("{id}.bin");
        let data = src.read(id, &name)?;
        ensure!(
            doc["asset"]["version"] == "2.0"
                && doc["buffers"].as_array().is_some_and(|a| a.len() == 1)
                && doc["buffers"][0]["uri"] == name
                && index(&doc["buffers"][0]["byteLength"])? == data.len()
                && doc["meshes"].as_array().is_some_and(|m| m.len() == count),
            "Unexpected model inventory for {id}"
        );
        Ok(Self { doc, data })
    }
    pub fn parts(&self, variant: usize) -> Result<&[Value]> {
        Ok(self.doc["meshes"][variant]["primitives"]
            .as_array()
            .context("No primitives")?)
    }
    fn accessor(&self, entry: &Value, kind: &str, values: usize) -> Result<(&[u8], usize)> {
        let a = &self.doc["accessors"][index(entry)?];
        let b = &self.doc["bufferViews"][index(&a["bufferView"])?];
        let width = match (kind, index(&a["componentType"])?) {
            ("SCALAR", 5123) => 2,
            ("SCALAR", 5125) => 4,
            ("VEC2" | "VEC3", 5126) => 4,
            _ => anyhow::bail!("Unsupported attribute type"),
        };
        ensure!(
            b["buffer"] == 0
                && a["type"] == kind
                && b.get("byteStride").is_none()
                && a.get("sparse").is_none()
                && a.get("normalized").is_none(),
            "Unexpected vertex layout"
        );
        let offset = |v: &Value| v.get("byteOffset").map(index).unwrap_or(Ok(0));
        let view = self
            .data
            .get(offset(b)?..)
            .and_then(|v| v.get(..index(&b["byteLength"]).ok()?))
            .context("Invalid view")?;
        let size = values * width;
        let bytes = index(&a["count"])?
            .checked_mul(size)
            .context("Too many elements")?;
        Ok((
            view.get(offset(a)?..)
                .and_then(|v| v.get(..bytes))
                .context("Invalid accessor")?,
            size,
        ))
    }
    pub fn material(&self, p: &Value) -> Result<&str> {
        self.doc["materials"][index(&p["material"])?]["name"]
            .as_str()
            .context("Missing material")
    }
    pub fn decode(&self, p: &Value, key: &str) -> Result<Part> {
        ensure!(p.get("mode").is_none_or(|v| *v == 4), "Expected triangles");
        let a = &p["attributes"];
        let (pos, _) = self.accessor(&a["POSITION"], "VEC3", 3)?;
        let (norm, _) = self.accessor(&a["NORMAL"], "VEC3", 3)?;
        let mut vertices = Vec::with_capacity(pos.len() / 12);
        ensure!(
            pos.len() == norm.len() && !pos.is_empty(),
            "Mismatched geometry"
        );
        let mat = &self.doc["materials"][index(&p["material"])?];
        let transform =
            &mat["pbrMetallicRoughness"]["baseColorTexture"]["extensions"]["KHR_texture_transform"];
        ensure!(
            transform.get("rotation").is_none(),
            "Unexpected texture rotation"
        );
        let get = |label: &str, d: [f32; 2]| -> Result<[f32; 2]> {
            if let Some(v) = transform.get(label) {
                Ok(serde_json::from_value(v.clone())?)
            } else {
                Ok(d)
            }
        };
        let [su, sv] = get("scale", [1.; 2])?;
        let [ou, ov] = get("offset", [0.; 2])?;
        let uvs = if let Some(v) = a.get("TEXCOORD_0") {
            let uv = self.accessor(v, "VEC2", 2)?.0;
            ensure!(
                uv.len() / 8 == pos.len() / 12,
                "Mismatched texture coordinates"
            );
            Some(uv.as_chunks::<8>().0)
        } else {
            ensure!(
                self.material(p)? == "fir_tree_01_trunk_c",
                "Missing texture coordinates"
            );
            None
        };
        for (i, (p, n)) in pos
            .as_chunks::<12>()
            .0
            .iter()
            .zip(norm.as_chunks::<12>().0)
            .enumerate()
        {
            let at = xyz(p);
            let uv = if let Some(list) = uvs {
                let [u, v] = vector(&list[i]);
                [u * su + ou, v * sv + ov]
            } else {
                // This one trunk has no UV attribute in the supplied glTF.
                [
                    (f64::from(at.0).atan2(f64::from(at.2)) / std::f64::consts::TAU) as f32,
                    -at.1 * 0.46,
                ]
            };
            vertices.push(Vertex::new(at, xyz(n), uv));
        }
        let (data, stride) = self.accessor(&p["indices"], "SCALAR", 1)?;
        let indices: Vec<_> = data
            .chunks_exact(stride)
            .map(|b| {
                if stride == 2 {
                    u32::from(u16::from_le_bytes(b.try_into().unwrap()))
                } else {
                    u32::from_le_bytes(b.try_into().unwrap())
                }
            })
            .collect();
        ensure!(
            !indices.is_empty()
                && indices.len().is_multiple_of(3)
                && indices.iter().all(|&j| (j as usize) < vertices.len()),
            "Invalid triangles"
        );
        let mut part = Part {
            key: key.to_string(),
            vertices,
            indices,
        };
        if uvs.is_none() {
            part.unwrap_seam();
        }
        Ok(part)
    }
}
