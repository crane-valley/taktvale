//! Build two independent, embedded GLBs entirely inside the consumer.
use crate::figures::{Figure, SIZE};
use anyhow::Result;
use serde_json::{Value, json};

#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

fn pad(bytes: &mut Vec<u8>, value: u8) {
    bytes.resize(bytes.len().next_multiple_of(4), value);
}

impl Buffer {
    fn view(&mut self, bytes: &[u8]) -> usize {
        pad(&mut self.bytes, 0);
        self.views
            .push(json!({"buffer":0, "byteOffset":self.bytes.len(),"byteLength":bytes.len()}));
        self.bytes.extend_from_slice(bytes);
        self.views.len() - 1
    }

    fn accessor(
        &mut self,
        view: usize,
        count: usize,
        offset: usize,
        component: u32,
        kind: &str,
    ) -> usize {
        self.accessors.push(json!({"bufferView":view, "byteOffset":offset, "componentType":component,"count":count,"type":kind}));
        self.accessors.len() - 1
    }

    fn floats<const N: usize>(&mut self, kind: &str, items: &[[f32; N]]) -> usize {
        let bytes: Vec<_> = items
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        let view = self.view(&bytes);
        self.accessor(view, items.len(), 0, 5126, kind)
    }
}

pub struct Asset {
    pub root: Value,
    pub bytes: Vec<u8>,
}

impl Asset {
    pub fn pack(&self) -> Vec<u8> {
        let mut json = serde_json::to_vec(&self.root).unwrap();
        pad(&mut json, b' ');
        let mut bin = self.bytes.clone();
        pad(&mut bin, 0);
        let mut result = b"glTF\x02\0\0\0".to_vec();
        result.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
        for (kind, chunk) in [(b"JSON", json), (b"BIN\0", bin)] {
            result.extend((chunk.len() as u32).to_le_bytes());
            result.extend(kind);
            result.extend(chunk);
        }
        result
    }
}

pub fn image(size: [u32; 2], pixels: &[u8]) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, size[0], size[1]);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(pixels)?;
        writer.finish()?;
    }
    Ok(png)
}

pub fn build(f: &Figure) -> Result<Asset> {
    let mut buffer = Buffer::default();
    // Interleaved positions, normals, UV, joint indices and UNORM8 weights.
    let mut stream = Vec::new();
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in &f.vertices {
        let p = v.point.array();
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        stream.extend(
            p.into_iter()
                .chain(v.normal.array())
                .chain(v.uv)
                .flat_map(f32::to_le_bytes),
        );
        stream.extend([
            v.joint,
            u8::from(v.tail != 0),
            0,
            0,
            255 - v.tail,
            v.tail,
            0,
            0,
        ]);
    }
    let vertices = buffer.view(&stream);
    buffer.views[vertices]["target"] = json!(34962);
    buffer.views[vertices]["byteStride"] = json!(40);
    let n = f.vertices.len();
    let positions = buffer.accessor(vertices, n, 0, 5126, "VEC3");
    buffer.accessors[positions]["min"] = json!(lo);
    buffer.accessors[positions]["max"] = json!(hi);
    let normals = buffer.accessor(vertices, n, 12, 5126, "VEC3");
    let uv = buffer.accessor(vertices, n, 24, 5126, "VEC2");
    let joints = buffer.accessor(vertices, n, 32, 5121, "VEC4");
    let weights = buffer.accessor(vertices, n, 36, 5121, "VEC4");
    buffer.accessors[weights]["normalized"] = json!(true);
    let triangles = buffer.view(
        &f.indices
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>(),
    );
    buffer.views[triangles]["target"] = json!(34963);
    let indices = buffer.accessor(triangles, f.indices.len(), 0, 5123, "SCALAR");
    let png = buffer.view(&image(SIZE, &f.pixels)?);
    let times = buffer.floats("SCALAR", &[[0.], [2.]]);
    buffer.accessors[times]["min"] = json!([0]);
    buffer.accessors[times]["max"] = json!([2]);
    let mut nodes = vec![json!({"mesh":0,"skin":0})];
    let mut matrices = Vec::new();
    let mut samplers = Vec::new();
    let mut channels = Vec::new();
    // Reverse node order so a child can precede its parent in the document.
    let count = f.joints.len();
    for (i, joint) in f.joints.iter().enumerate() {
        let [x, y, z] = joint.pivot.array();
        matrices.push([
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., -x, -y, -z, 1.,
        ]);
        let origin = if i == 0 {
            joint.pivot
        } else {
            joint.pivot - f.joints[i - 1].pivot
        };
        let mut node = json!({"name":joint.name,"translation":origin.array()});
        if i + 1 < count {
            node["children"] = json!([count - i - 1]);
        }
        nodes.insert(1, node);
        if joint.angles != [0.; 2] {
            let quats = joint.angles.map(|deg| {
                let (s, c) = (deg.to_radians() * 0.5).sin_cos();
                [0., 0., s, c]
            });
            let output = buffer.floats("VEC4", &quats);
            channels.push(
                json!({"sampler":samplers.len(),"target":{"node":count-i,"path":"rotation"}}),
            );
            samplers.push(json!({"input":times,"output":output,"interpolation":"LINEAR"}));
        }
    }
    if f.travel != 0. {
        let output = buffer.floats(
            "VEC3",
            &[f.translation(0.).array(), f.translation(2.).array()],
        );
        channels
            .push(json!({"sampler":samplers.len(),"target":{"node":count,"path":"translation"}}));
        samplers.push(json!({"input":times,"output":output}));
    }
    let inverse = buffer.floats("MAT4", &matrices);
    let [r, g, b] = f.tint;
    let root = json!({
        "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,count]}],
        "buffers":[{"byteLength":buffer.bytes.len()}],
        "bufferViews":buffer.views, "accessors":buffer.accessors,
        "nodes": nodes, "skins":[{"skeleton":count,"inverseBindMatrices":inverse,
            "joints":(1..=count).rev().collect::<Vec<_>>()}],
        "animations":[{"name":"motion","channels":channels,"samplers":samplers}],
        "images":[{"bufferView":png,"mimeType":"image/png"}],
        "textures":[{"source":0,"sampler":0}],
        "samplers":[{"minFilter":9729,"magFilter":9729}],
        "materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"baseColorFactor":[r,g,b,1.],"metallicFactor":0.}}],
        "meshes":[{"primitives":[{"material":0,"attributes":{
            "POSITION":positions,"NORMAL":normals,"TEXCOORD_0":uv,"JOINTS_0":joints,"WEIGHTS_0":weights
        },"indices":indices}]}]
    });
    Ok(Asset {
        root,
        bytes: buffer.bytes,
    })
}
