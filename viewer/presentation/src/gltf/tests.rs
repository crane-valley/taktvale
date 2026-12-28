use super::*;
use serde_json::{Value, json};

fn glb(doc: &Value, bytes: &[u8]) -> Vec<u8> {
    let mut data = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
    for (chunk, kind, pad) in [
        (doc.to_string().as_bytes(), b"JSON", 32),
        (bytes, b"BIN\0", 0),
    ] {
        let len = chunk.len().next_multiple_of(4);
        data.extend((len as u32).to_le_bytes());
        data.extend(kind);
        data.extend(chunk);
        data.resize(data.len().next_multiple_of(4), pad);
    }
    let size = data.len() as u32;
    data[8..12].copy_from_slice(&size.to_le_bytes());
    data
}

// A non-indexed static triangle with normalized UVs, an RGB image and a
// parent animated by a cubic spline over [1, 3] seconds.
fn triangle() -> (Value, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut views = Vec::new();
    let mut append = |v: Vec<u8>| {
        views.push(json!({"buffer":0,"byteOffset":bytes.len(),"byteLength":v.len()}));
        bytes.extend(v);
    };
    let words = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    append(words(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]));
    append(words(&[0., 0., 1.].repeat(3)));
    append(
        [0u16, 0, 65535, 0, 0, 65535]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect(),
    );
    append(words(&[1., 3.]));
    append(words(&[
        0., 0., 0., 0., 0., 0., 4., 0., 0., -2., 0., 0., 8., 0., 0., 0., 0., 0.,
    ]));
    let mut rgb = vec![];
    {
        let mut png = png::Encoder::new(&mut rgb, 1, 1);
        png.set_color(png::ColorType::Rgb);
        png.write_header()
            .unwrap()
            .write_image_data(&[20, 140, 240])
            .unwrap();
    }
    append(rgb);
    let doc = json!({
        "asset":{"version":"2.0"}, "scenes":[{"nodes":[1]}],
        "nodes":[{"mesh":0,"translation":[0,1,0]}, {"children":[0]}],
        "buffers":[{"byteLength":bytes.len()}],"bufferViews":views,
        "accessors":[
            {"bufferView":0,"componentType":5126,"type":"VEC3","count":3,"min":[0,0,0],"max":[1,1,0]},
            {"bufferView":1,"componentType":5126,"type":"VEC3","count":3},
            {"bufferView":2,"componentType":5123,"type":"VEC2","count":3,"normalized":true},
            {"bufferView":3,"componentType":5126,"type":"SCALAR","count":2,"min":[1],"max":[3]},
            {"bufferView":4,"componentType":5126,"type":"VEC3","count":6}
        ],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"material":0}]}],
        "animations":[{"samplers":[{"input":3,"output":4,"interpolation":"CUBICSPLINE"}],
            "channels":[{"sampler":0,"target":{"node":1,"path":"translation"}}]}],
        "images":[{"bufferView":5,"mimeType":"image/png"}],"textures":[{"source":0}],
        "materials":[{"doubleSided":true,"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]
    });
    (doc, bytes)
}

fn first_x(pose: &Pose) -> f32 {
    f32::from_le_bytes(
        pose.parts().next().unwrap().vertices[..4]
            .try_into()
            .unwrap(),
    )
}

#[test]
fn cubic_tangents_scale_with_key_duration_and_placement() {
    let (doc, bytes) = triangle();
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    assert_eq!(model.images()[0].rgba, [20, 140, 240, 255]);
    let mut pose = Pose::default();
    let placement = Transform {
        translation: [1., 0., 0.],
        scale: [2., 1., 1.],
        ..Default::default()
    };
    for (t, x) in [(0., 1.), (1., 1.), (2., 12.), (3., 17.), (5., 17.)] {
        model.sample(Some(0), t, placement, &mut pose).unwrap();
        assert_eq!(first_x(&pose), x);
    }
    model.sample(None, 2., placement, &mut pose).unwrap();
    assert_eq!(first_x(&pose), 1.);
    let part = pose.parts().next().unwrap();
    assert!(part.double_sided);
    let read = |n: usize| f32::from_le_bytes(part.vertices.as_chunks::<4>().0[n]);
    assert_eq!([read(1), read(10), read(16), read(27)], [1., 3., 1., 1.]);
    assert!(model.sample(Some(1), 1., placement, &mut pose).is_err());
    assert_eq!(pose.parts().len(), 0);
}

#[test]
fn step_changes_at_the_key_and_a_failed_scale_leaves_no_old_draw() {
    let (mut doc, mut bytes) = triangle();
    doc["accessors"][4]["count"] = json!(2);
    let values = doc["bufferViews"][4]["byteOffset"].as_u64().unwrap() as usize;
    doc["animations"][0]["samplers"][0]["interpolation"] = json!("STEP");
    bytes[values + 12..values + 16].copy_from_slice(&7f32.to_le_bytes());
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    let mut pose = Pose::default();
    for (t, x) in [(2.99, 0.), (3., 7.)] {
        model
            .sample(Some(0), t, Transform::default(), &mut pose)
            .unwrap();
        assert_eq!(first_x(&pose), x);
    }
    doc["animations"][0]["channels"][0]["target"]["path"] = json!("scale");
    doc["animations"][0]["samplers"][0]["interpolation"] = json!("LINEAR");
    for (dst, v) in bytes[values..values + 24]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([1f32, 1., 1., -1., 1., 1.])
    {
        *dst = v.to_le_bytes();
    }
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    assert!(
        model
            .sample(Some(0), 2., Transform::default(), &mut pose)
            .is_err()
    );
    assert!(pose.joints().is_empty() && pose.parts().len() == 0);
}

#[test]
fn invalid_containers_untrusted_ranges_and_unsupported_features_fail_closed() {
    let (doc, bytes) = triangle();
    let valid = glb(&doc, &bytes);
    for end in 0..valid.len() {
        assert!(Model::from_glb(&valid[..end]).is_err());
        if end >= 12 {
            let mut short = valid[..end].to_vec();
            short[8..12].copy_from_slice(&(end as u32).to_le_bytes());
            assert!(Model::from_glb(&short).is_err(), "accepted prefix {end}");
        }
    }
    let mut overlong = valid.clone();
    overlong[12..16].copy_from_slice(&(valid.len() as u32).to_le_bytes());
    assert_eq!(
        Model::from_glb(&overlong).err().unwrap().to_string(),
        "Truncated GLB chunk"
    );
    for (at, value) in [(0, 0), (4, 1), (12, 0xff), (16, b'X')] {
        let mut bad = valid.clone();
        bad[at] = value;
        assert!(Model::from_glb(&bad).is_err());
    }
    assert!(super::json::read(br#"{"nodes":[],"\u006Eodes":[]}"#).is_err());
    for (pointer, wrong) in [
        (
            "/buffers/0",
            json!({"byteLength":bytes.len(),"uri":"external.bin"}),
        ),
        ("/bufferViews/0/byteOffset", json!(u64::MAX)),
        ("/accessors/0/count", json!(u64::MAX)),
        ("/accessors/0/max", json!([0, 0, 0])),
        ("/accessors/1/type", json!("VEC2")),
        ("/accessors/2/normalized", json!(false)),
        ("/accessors/4/count", json!(5)),
        ("/images/0", json!({"uri":"external.png"})),
        ("/animations/0/channels/0/target/path", json!("weights")),
        ("/nodes/0/translation", json!([1e99, 0, 0])),
        ("/textures/0/source", json!(100000)),
        ("/materials/0/doubleSided", json!("yes")),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(pointer).unwrap() = wrong;
        assert!(Model::from_glb(&glb(&bad, &bytes)).is_err(), "{pointer}");
    }
    for offset in [0, 36, bytes.len() - 1] {
        let mut bad = bytes.clone();
        if offset == bytes.len() - 1 {
            bad[offset] ^= 1;
        } else {
            bad[offset..offset + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        }
        assert!(Model::from_glb(&glb(&doc, &bad)).is_err(), "{offset}");
    }
}

#[test]
fn shared_mesh_materials_follow_primitive_order_and_negative_scale() {
    let (mut doc, bytes) = triangle();
    let second = doc["meshes"][0]["primitives"][0].clone();
    doc["meshes"][0]["primitives"]
        .as_array_mut()
        .unwrap()
        .push(second);
    doc["meshes"][0]["primitives"][1]["material"] = json!(1);
    doc["materials"].as_array_mut().unwrap().push(json!({"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"baseColorFactor":[0.5,0.25,1,1]}}));
    doc["nodes"][0] = json!({"mesh":0,"matrix":[-1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]});
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    let mut pose = Pose::default();
    model
        .sample(None, 0., Transform::default(), &mut pose)
        .unwrap();
    let parts: Vec<_> = pose.parts().collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].vertices, parts[1].vertices);
    assert_eq!(parts[1].factor, [0.5, 0.25, 1.]);
    let read = |word: usize| f32::from_le_bytes(parts[0].vertices.as_chunks::<4>().0[word]);
    assert_eq!([read(10), read(11), read(20), read(21)], [0., 1., -1., 0.]);
    doc["nodes"][0]["matrix"][4] = json!(0.25);
    assert!(Model::from_glb(&glb(&doc, &bytes)).is_err());
}

fn skinned_triangle() -> (Value, Vec<u8>) {
    let (mut doc, mut bytes) = triangle();
    doc["nodes"] = json!([{"mesh":0,"skin":0},{"children":[2]},{}]);
    doc["scenes"][0]["nodes"] = json!([0, 1]);
    doc["skins"] = json!([{"joints":[1,2]}]);
    let attrs = &mut doc["meshes"][0]["primitives"][0]["attributes"];
    attrs["JOINTS_0"] = json!(5);
    attrs["WEIGHTS_0"] = json!(6);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    let offset = bytes.len();
    bytes.extend([0, 1, 0, 0].repeat(3));
    bytes.extend(
        [1f32, 0., 0., 0., 1., 0., 0., 0., 0.5, 0.5, 0., 0.]
            .into_iter()
            .flat_map(f32::to_le_bytes),
    );
    doc["buffers"][0]["byteLength"] = json!(bytes.len());
    for (view, start, len, ty) in [(6, offset, 12, 5121), (7, offset + 12, 48, 5126)] {
        doc["bufferViews"]
            .as_array_mut()
            .unwrap()
            .push(json!({"buffer":0,"byteOffset":start,"byteLength":len}));
        doc["accessors"]
            .as_array_mut()
            .unwrap()
            .push(json!({"bufferView":view,"componentType":ty,"count":3,"type":"VEC4"}));
    }
    (doc, bytes)
}

#[test]
fn skin_winding_includes_joint_reflection_and_placement() {
    let (mut doc, bytes) = skinned_triangle();
    doc["nodes"][1]["scale"] = json!([-1, 1, 1]);
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    let mut pose = Pose::default();
    for (x, expected) in [(1., [0., 1., -1., 0.]), (-1., [1., 0., 0., 1.])] {
        let placement = Transform {
            scale: [x, 1., 1.],
            ..Transform::default()
        };
        model.sample(None, 0., placement, &mut pose).unwrap();
        let part = pose.parts().next().unwrap();
        let read = |word: usize| f32::from_le_bytes(part.vertices.as_chunks::<4>().0[word]);
        assert_eq!([read(10), read(11), read(20), read(21)], expected);
        assert_eq!(read(15), 1.);
    }
}

#[test]
fn collapsed_blend_uses_the_first_strongest_joint_for_the_normal() {
    let (mut doc, bytes) = skinned_triangle();
    doc["nodes"][2]["rotation"] = json!([1, 0, 0, 0]);
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    let mut pose = Pose::default();
    model
        .sample(None, 0., Transform::default(), &mut pose)
        .unwrap();
    let part = pose.parts().next().unwrap();
    let read = |word: usize| f32::from_le_bytes(part.vertices.as_chunks::<4>().0[word]);
    assert_eq!(
        [read(20), read(21), read(22), read(23), read(24), read(25)],
        [0., 0., 0., 0., 0., 1.]
    );
    doc["nodes"][2] = json!({"scale":[-2,1,1]});
    let mixed = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    assert!(
        mixed
            .sample(None, 0., Transform::default(), &mut pose)
            .is_err()
    );
    assert_eq!(pose.parts().len(), 0);
    assert!(pose.joints().is_empty());
}

#[test]
fn nearly_collapsed_blend_does_not_invert_a_rounding_error() {
    let (mut doc, bytes) = skinned_triangle();
    // A half turn about a non-cardinal axis leaves a small residual in f32.
    doc["nodes"][2]["rotation"] = json!([1. / 3., 2. / 3., 2. / 3., 0.]);
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    let mut pose = Pose::default();
    for scale in [0.01, 1., 100.] {
        let placement = Transform {
            scale: [scale; 3],
            ..Transform::default()
        };
        model.sample(None, 0., placement, &mut pose).unwrap();
        let part = pose.parts().next().unwrap();
        let read = |word: usize| f32::from_le_bytes(part.vertices.as_chunks::<4>().0[word]);
        let position = V(read(20), read(21), read(22)) * (1. / scale);
        assert!((position - V(2. / 9., 4. / 9., 4. / 9.)).length() < 1e-5);
        assert!((V(read(23), read(24), read(25)) - crate::math::Z).length() < 1e-5);
    }
}

#[test]
fn rotated_inverse_bind_matches_a_second_joint_out_of_plane() {
    let (mut doc, mut bytes) = skinned_triangle();
    let h = std::f32::consts::FRAC_1_SQRT_2;
    doc["nodes"][1]["rotation"] = json!([h, 0, 0, h]);
    doc["nodes"][2]["rotation"] = json!([0, h, 0, h]);
    doc["skins"][0]["inverseBindMatrices"] = json!(7);
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":bytes.len(),"byteLength":128}));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":8,"componentType":5126,"count":2,"type":"MAT4"}));
    // Both palette entries rotate first about Y, then X, mapping (x,y,z) to (z,x,y).
    bytes.extend(
        [
            0f32, 0., -1., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 0., 0., 1., 1., 0., 0., 0., 0.,
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]
        .into_iter()
        .flat_map(f32::to_le_bytes),
    );
    doc["buffers"][0]["byteLength"] = json!(bytes.len());
    let model = Model::from_glb(&glb(&doc, &bytes)).unwrap();
    let mut pose = Pose::default();
    model
        .sample(None, 0., Transform::default(), &mut pose)
        .unwrap();
    for (v, p) in pose
        .parts()
        .next()
        .unwrap()
        .vertices
        .as_chunks::<40>()
        .0
        .iter()
        .zip([V::default(), crate::math::Y, crate::math::Z])
    {
        let read = |word: usize| f32::from_le_bytes(v.as_chunks::<4>().0[word]);
        assert!((V(read(0), read(1), read(2)) - p).length() < 1e-5);
        assert!((V(read(3), read(4), read(5)) - crate::math::X).length() < 1e-5);
    }
}

#[test]
fn distinct_vertex_accessors_in_one_view_require_a_stride() {
    let (mut doc, bytes) = triangle();
    doc["bufferViews"][0]["byteLength"] = json!(72);
    doc["accessors"][1]["bufferView"] = json!(0);
    doc["accessors"][1]["byteOffset"] = json!(36);
    assert!(Model::from_glb(&glb(&doc, &bytes)).is_err());
    doc["bufferViews"][0]["byteStride"] = json!(12);
    Model::from_glb(&glb(&doc, &bytes)).unwrap();
}

#[test]
fn a_binary_image_has_an_exact_extent() {
    let (mut doc, mut bytes) = triangle();
    let len = doc["bufferViews"][5]["byteLength"].as_u64().unwrap();
    bytes.push(0);
    doc["buffers"][0]["byteLength"] = json!(bytes.len());
    doc["bufferViews"][5]["byteLength"] = json!(len + 1);
    assert!(Model::from_glb(&glb(&doc, &bytes)).is_err());
}

#[test]
fn normals_follow_the_inverse_transpose_including_reflection() {
    let m = Transform {
        scale: [-2., 1., 1.],
        ..Transform::default()
    }
    .affine()
    .unwrap();
    let (normal, mirrored) = m.normal(V(1., 1., 0.).unit(), Affine::IDENTITY).unwrap();
    assert!(mirrored);
    assert!((normal - V(-1., 2., 0.).unit()).length() < 1e-6);
    assert!(
        Transform {
            scale: [0., 1., 1.],
            ..Transform::default()
        }
        .affine()
        .is_err()
    );
}
