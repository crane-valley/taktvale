//! Select damp upward-facing patches directly on the scanned surface.
use super::{Site, ground::noise, site::Instance};
use crate::{
    forest_pack::STRIDE,
    math::{V, Y},
    mesh::Noise,
};
use anyhow::{Result, ensure};
use std::f32::consts::TAU;

fn point(bytes: &[u8], i: u32) -> V {
    let offset = i as usize * STRIDE;
    let f = |k: usize| f32::from_le_bytes(bytes[offset + k..offset + k + 4].try_into().unwrap());
    V(f(0), f(4), f(8))
}

pub(super) fn seed(site: &mut Site) -> Result<()> {
    let density = site.scene.forest.moss;
    if density == 0. {
        return Ok(());
    }
    let mut r = Noise::seed(site.scene.seed ^ 0x89e10);
    let mut tips = vec![];
    let mut visited = 0u32;
    'models: for (key, objects) in &site.props {
        if !objects.iter().any(|o| o.kind == 12) {
            continue;
        }
        let target = site
            .pack
            .index
            .models
            .get(key)
            .ok_or_else(|| anyhow::anyhow!("Missing model {key}"))?;
        let page = &target.levels[1.min(target.levels.len() - 1)];
        let bytes = site.pack.geometry(page)?;
        for &object in objects {
            if object.kind != 12
                || object.pos.0.hypot(object.pos.2) > 12.
                || object.basis[0].length() < 0.36
            {
                continue;
            }
            visited = visited.saturating_add(page.triangles());
            if visited > 1_400_000 {
                break 'models;
            }
            let mut data = bytes.as_slice();
            for group in &page.groups {
                let (part, next) = data.split_at(group.bytes());
                data = next;
                let (vertices, indices) = part.split_at(group.vertices as usize * STRIDE);
                for tri in indices.as_chunks::<12>().0 {
                    let vertex = |off: usize| {
                        let index = u32::from_le_bytes(tri[off..off + 4].try_into().unwrap());
                        object.transform(point(vertices, index))
                    };
                    let (a, b, c) = (vertex(0), vertex(4), vertex(8));
                    let cross = (b - a).cross(c - a);
                    if cross.1 <= 0.000002 {
                        continue;
                    }
                    let normal = cross.unit();
                    if normal.1 < 0.29 {
                        continue;
                    }
                    let count = (cross.1 * 154. * density + r.next()).min(30.) as u32;
                    for _ in 0..count {
                        let u = r.next().sqrt();
                        let p = a.blend(b.blend(c, r.next()), u);
                        if p.1 < 0.045 || p.1 < site.ground.height(p.0, p.2) - 0.015 {
                            continue;
                        }
                        let growth =
                            0.72 * noise(p.0 * 2.15, p.2 * 2.15) + 0.28 * noise(p.0 * 9., p.2 * 9.);
                        if growth + normal.1 * 0.2 < 0.59 + 0.11 * r.next() {
                            continue;
                        }
                        let tint = r.between(0.68, 1.16);
                        let inst = Instance::new(
                            p - normal * 0.012,
                            r.next() * TAU,
                            r.between(1.8, 4.4),
                            7,
                        )
                        .slope(normal.blend(Y, 0.45).unit())
                        .colour(V(tint * 1.09, tint * 1.37, tint * 0.67));
                        tips.push(((r.next() * 12.) as usize, inst));
                        if tips.len() >= 16000 {
                            break 'models;
                        }
                    }
                }
            }
            ensure!(data.is_empty(), "Extra mesh data");
        }
    }
    for (i, obj) in tips {
        site.place(&format!("moss-{i}"), obj);
    }
    Ok(())
}
