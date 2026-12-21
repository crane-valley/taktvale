//! Capture what the input assembler actually supplied to the shader.
use crate::archive::{Page, STRIDE};
use anyhow::{Context, Result, ensure};
use std::ops::Range;

pub const WIDTH: u32 = 256;
pub const SHADER: &str = include_str!("fetch.wgsl");

// Slot zero must never be drawn. The rotations permute axes with exact
// coefficients so the comparison does not depend on fused multiply-add.
const INSTANCES: [[f32; 16]; 4] = [
    [0.; 16],
    [
        0., 0., -1., 1., 0., 1., 0., -2., 1., 0., 0., 4., 0.25, 0.5, 0.75, 2.25,
    ],
    [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0.5, 0.75, 1., 2.75,
    ],
    [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0.75, 0.25, 0.5, 3.25,
    ],
];

pub struct Draw<'a> {
    pub page: &'a [u8],
    pub vertices: Range<u64>,
    pub indices: Range<u64>,
    pub instances: Vec<u8>,
    pub height: u32,
}

impl<'a> Draw<'a> {
    pub(crate) fn new(page: &Page, data: &'a [u8]) -> Result<Self> {
        let mut start = 0;
        for group in &page.groups {
            let end = start + group.bytes() as u64;
            if group.material == "sprays" {
                let split = start + u64::from(group.vertices) * STRIDE as u64;
                ensure!(
                    start > 0 && end <= data.len() as u64,
                    "Expected a nonzero spray offset"
                );
                let height = group.vertices.div_ceil(WIDTH) * 3;
                ensure!(height <= 2048, "Spray fixture too large");
                return Ok(Self {
                    page: data,
                    vertices: start..split,
                    indices: split..end,
                    instances: INSTANCES
                        .into_iter()
                        .flatten()
                        .flat_map(f32::to_le_bytes)
                        .collect(),
                    height,
                });
            }
            start = end;
        }
        anyhow::bail!("Missing spray geometry")
    }

    pub(crate) fn expected(&self) -> Result<Vec<u8>> {
        let mut pixels = vec![0; self.height as usize * WIDTH as usize * 16];
        let vertices = &self.page[self.vertices.start as usize..self.vertices.end as usize];
        let indices = &self.page[self.indices.start as usize..self.indices.end as usize];
        for index in indices.as_chunks::<4>().0 {
            let i = u32::from_le_bytes(*index) as usize;
            let v = vertices
                .as_chunks::<36>()
                .0
                .get(i)
                .context("Invalid spray index")?;
            let data = decode(v);
            for (lane, values) in data.into_iter().enumerate() {
                let at = pixel(i, lane) * 16;
                for (word, value) in pixels[at..at + 16]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(values)
                {
                    word.copy_from_slice(&value.to_le_bytes());
                }
            }
        }
        Ok(pixels)
    }
}

const _: () = assert!(STRIDE == 36);

fn pixel(index: usize, lane: usize) -> usize {
    let w = WIDTH as usize;
    (3 * (index / w) + lane) * w + index % w
}

fn decode(v: &[u8; 36]) -> [[u32; 4]; 3] {
    let words = v.as_chunks::<4>().0;
    let f = |i: usize| f32::from_le_bytes(words[i]);
    // SNORM maps both most negative integers to -1. Repack canonically.
    let sn8 = |i: usize| u32::from_le_bytes(words[i].map(|n| (n as i8).max(-127) as u8));
    let sn16 = |i: usize| {
        let v = words[i].as_chunks::<2>().0;
        let s = |k: usize| i16::from_le_bytes(v[k]).max(-32767) as u16 as u32;
        s(0) | s(1) << 16
    };
    [
        [f(2) + 1., f(1) - 2., -f(0) + 4., 2.25].map(f32::to_bits),
        [sn8(3), sn8(4), sn16(7), sn16(8)],
        [f(5), f(6), 0.75 + 2. * 0.25 + 4. * 0.5, 3.25].map(f32::to_bits),
    ]
}

pub(crate) fn verify(expected: &[u8], got: &[u8]) -> Result<()> {
    ensure!(
        got.len() == expected.len(),
        "Vertex readback length {} != {}",
        got.len(),
        expected.len()
    );
    if let Some(i) = expected.iter().zip(got).position(|(a, b)| a != b) {
        let x = (i / 16) % WIDTH as usize;
        let y = (i / 16) / WIDTH as usize;
        let index = y / 3 * WIDTH as usize + x;
        let field = [
            ["world.x", "world.y", "world.z", "style.w"],
            ["normal", "tangent", "hinge.xy", "hinge.zw"],
            ["uv.x", "uv.y", "tint", "style.w"],
        ][y % 3][i % 16 / 4];
        let off = i / 4 * 4;
        anyhow::bail!(
            "Vertex {index} instance {} {field}: expected {:02x?}, got {:02x?}",
            1 + y % 3,
            &expected[off..off + 4],
            &got[off..off + 4]
        );
    }
    Ok(())
}
