//! Fit two views of a spray to each repeated twig in the pinned crown meshes.
use crate::{
    mesh::{Part, Vertex},
    vector::{V, X, Y},
};
use anyhow::{Result, ensure};
use std::ops::Range;

// At a gap the completed index prefix and remaining suffix address disjoint
// vertex ranges. Each woody core precedes a run of six- or ten-vertex needles.
fn sprays(part: &Part) -> Vec<(Range<usize>, usize)> {
    let tris = part.indices.as_chunks::<3>().0;
    let mut right = vec![u32::MAX; tris.len() + 1];
    for (i, &[a, b, c]) in tris.iter().enumerate().rev() {
        right[i] = right[i + 1].min(a).min(b).min(c);
    }
    let mut groups = vec![];
    let (mut high, mut start, mut begin, mut stem) = (0, 0, 0, 0);
    let mut leaves = false;
    for (i, &[a, b, c]) in tris.iter().enumerate() {
        high = high.max(a).max(b).max(c);
        if high >= right[i + 1] {
            continue;
        }
        let end = high as usize + 1;
        let size = end - start;
        let needle = matches!(size, 6 | 10);
        if !needle && leaves {
            groups.push((begin..start, stem));
            begin = start;
            stem = size;
        }
        if start == 0 {
            stem = size;
        }
        leaves = needle;
        start = end;
    }
    if leaves {
        groups.push((begin..start, stem));
    }
    groups
}
fn patch(stem: usize, count: usize) -> [f32; 4] {
    // Insets in the source needle atlas. Rows increase towards the woody base.
    match (stem, count) {
        (49, _) => [0.53, 0.091, 0.593, 0.238],
        (25, _) => [0.379, 0.28, 0.464, 0.39],
        (61, 0..=2500) if count != 1731 && count != 1911 => [0.488, 0.251, 0.634, 0.405],
        (61, _) => [0.184, 0.037, 0.432, 0.319],
        (127, _) => [0.298, 0.401, 0.646, 0.785],
        (279, _) => [0.633, 0.442, 0.964, 0.838],
        _ => [0.65, 0.03, 0.947, 0.377],
    }
}
fn fit(dst: &mut Part, points: &[Vertex], stem: usize) {
    let root = points[..5].iter().fold(V::default(), |s, v| s + v.p) * 0.2;
    let centre = points.iter().fold(V::default(), |s, v| s + v.p) * (1. / points.len() as f32);
    let axis = (centre - root).unit();
    let mut lateral = V::default();
    let mut reach = 0f32;
    for v in points {
        let w = v.p - root;
        let a = w.dot(axis);
        let across = w - axis * a;
        if across.dot(across) > lateral.dot(lateral) {
            lateral = across;
        }
        reach = reach.max(a);
    }
    if reach < 0.001 {
        return;
    }
    let [u0, v0, u1, v1] = patch(stem, points.len());
    let first = if lateral.length() > 0.0001 {
        lateral.unit()
    } else {
        axis.cross(if axis.1.abs() > 0.9 { X } else { Y }).unit()
    };
    let mut width = 0.5 * reach * (u1 - u0) / (v1 - v0);
    width = width.max(lateral.length() * 0.78).min(reach * 0.65);
    for (side, scale) in [(first, 1.), (axis.cross(first), 0.68)] {
        let n = side.cross(axis).unit();
        let make = |x: f32, y: f32| {
            let p =
                root + axis * (reach * (y * 1.08 - 0.045)) + side * (width * (2. * x - 1.) * scale);
            let uv = [u0 + x * (u1 - u0), v1 - y * (v1 - v0)];
            Vertex {
                pivot: root,
                bend: y,
                ..Vertex::new(p, n, uv)
            }
        };
        dst.quad([make(0., 0.), make(1., 0.), make(0., 1.), make(1., 1.)]);
    }
}
pub fn fit_sprays(part: &Part, key: &str) -> Result<Part> {
    let mut dst = Part::empty(key);
    for (range, stem) in sprays(part) {
        ensure!(range.len() >= 5 && stem >= 25, "Unexpected needle layout");
        fit(&mut dst, &part.vertices[range], stem);
    }
    ensure!(
        !dst.indices.is_empty() && dst.indices.len() * 30 < part.indices.len(),
        "Expected a reduced crown for {key}"
    );
    Ok(dst)
}
