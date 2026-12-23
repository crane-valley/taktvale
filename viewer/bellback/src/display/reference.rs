//! Independent scalar check of every output vertex in a captured pose.
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use taktvale_bellback::{
    math::V,
    rig::{Batch, Book},
};

fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn vector(bytes: &[u8], offset: usize) -> V {
    let at = |i| f32::from_bits(word(bytes, i));
    V(at(offset), at(offset + 4), at(offset + 8))
}

pub(super) fn compare(book: &Book, batch: &Batch, bytes: &[u8]) -> Result<Value> {
    ensure!(
        bytes.len() == batch.vertices as usize * 40,
        "Unexpected vertex count"
    );
    let mut vertices = bytes.as_chunks::<40>().0.iter();
    let mut errors = [0f32; 10];
    let mut compressed = 0;
    for joint in batch.poses.as_chunks::<112>().0 {
        let start = word(joint, 0) as usize * 4;
        let end = start + word(joint, 8) as usize * 4;
        let origin = vector(joint, 16);
        let bend = vector(joint, 80);
        let draped = word(joint, 28) == 1f32.to_bits();
        let floor = f32::from_bits(word(joint, 92));
        let x = vector(joint, 32);
        let y = vector(joint, 48);
        let z = vector(joint, 64);
        for key in book.bytes[start..end].as_chunks::<4>().0 {
            let index = u32::from_le_bytes(*key) as usize * 4;
            let point = &book.bytes[index..index + 16];
            let p = |i: usize| i16::from_le_bytes([point[i], point[i + 1]]) as f32 / 8192.;
            let mut pos =
                origin + x * p(0) + y * p(2) + z * p(4) + bend * (point[11] as f32 / 255.);
            let n = |i: usize| ((point[i] as i8) as f32 / 127.).max(-1.);
            let mut slope = x * (n(8) / x.dot(x)) + y * (n(9) / y.dot(y)) + z * (n(10) / z.dot(z));
            // The reciprocal soft floor joins the unmodified sheet at
            // 4 cm with unit slope. Transform its normal by the inverse slope.
            let d = pos.1 - floor;
            if draped && d < 0.04 {
                let inverse = 2. - d / 0.04;
                pos.1 = floor + 0.04 / inverse;
                slope.1 *= inverse * inverse;
                compressed += 1;
            }
            let normal = slope.unit();
            let tint = 96 + point[7] as usize * 4;
            let channel = |k: usize| {
                f32::from(point[12 + k]) * f32::from(joint[tint + 2 - k]) / (255. * 255.)
            };
            let values = [
                pos.0,
                pos.1,
                pos.2,
                normal.0,
                normal.1,
                normal.2,
                channel(0),
                channel(1),
                channel(2),
                f32::from(point[6]),
            ];
            let vertex = vertices.next().expect("Validated part count");
            for (i, want) in values.into_iter().enumerate() {
                let got = f32::from_bits(word(vertex, i * 4));
                let error = (got - want).abs();
                ensure!(
                    error <= 0.00002,
                    "Pose mismatch at field {i}: got {got}, expected {want}"
                );
                errors[i] = errors[i].max(error);
            }
        }
    }
    ensure!(vertices.next().is_none(), "Unverified pose tail");
    Ok(
        json!({"vertices":batch.vertices,"soft_floor_vertices":compressed,"max_abs_by_field":errors,"tolerance":0.00002}),
    )
}
