//! Model slots refer to the sorted, pinned pack directory. Preserve order inside each group.
use super::super::{
    scene::vec3,
    site::{Instance, Site},
};
use crate::{
    forest_pack::{
        Index,
        fields::{Reader, Writer},
    },
    math::V,
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

pub(super) struct Layout {
    pub props: BTreeMap<String, Vec<Instance>>,
    pub obstacles: Vec<(V, f32)>,
    pub fire: V,
    pub light: V,
}

pub(super) fn write(w: &mut Writer, site: &Site) -> Result<()> {
    w.floats(site.fire.array());
    w.floats(site.light.array());
    w.word(site.obstacles.len().try_into()?);
    for (p, r) in &site.obstacles {
        w.floats(p.array());
        w.floats([*r]);
    }
    w.byte(site.props.len().try_into()?);
    for (slot, name) in site.pack.index.models.keys().enumerate() {
        let Some(group) = site.props.get(name) else {
            continue;
        };
        w.byte(slot.try_into()?);
        w.word(group.len().try_into()?);
        for inst in group {
            w.floats(inst.pos.array());
            for axis in inst.basis {
                w.floats(axis.array());
            }
            w.floats(inst.tint.array());
            w.word(inst.kind);
        }
    }
    Ok(())
}

fn point(r: &mut Reader<'_>) -> Result<V> {
    let p = r.floats()?;
    ensure!(
        p.iter().all(|v| v.abs() <= 256.),
        "Outside the local forest"
    );
    Ok(vec3(p))
}

fn instance(r: &mut Reader<'_>) -> Result<Instance> {
    let pos = point(r)?;
    let basis = [vec3(r.floats()?), vec3(r.floats()?), vec3(r.floats()?)];
    let tint = r.floats()?;
    let kind = r.word()?;
    let [x, y, z] = basis;
    ensure!(
        basis.iter().all(|a| a.dot(*a) <= 64.)
            && x.cross(y).dot(z) > 1e-9
            && tint.into_iter().all(|v| (0.0..=4.).contains(&v))
            && matches!(kind, 1..=10 | 12 | 13),
        "Invalid forest instance"
    );
    Ok(Instance {
        pos,
        basis,
        tint: vec3(tint),
        kind,
    })
}

pub(super) fn read(mut r: Reader<'_>, index: &Index) -> Result<Layout> {
    let fire = point(&mut r)?;
    let light = point(&mut r)?;
    let count = r.word()? as usize;
    ensure!(
        count <= 8192 && count * 16 <= r.0.len(),
        "Invalid obstacle count"
    );
    let mut obstacles = Vec::with_capacity(count);
    for _ in 0..count {
        let p = point(&mut r)?;
        let [radius] = r.floats()?;
        ensure!(radius > 0. && radius <= 8., "Invalid forest obstacle");
        obstacles.push((p, radius));
    }
    let names: Vec<_> = index.models.keys().collect();
    let mut props = BTreeMap::new();
    let mut remaining = 90000;
    let mut first = 0;
    for _ in 0..r.count(1, 160)? {
        let slot = usize::from(r.byte()?);
        let name = *names.get(slot).context("Unknown forest model slot")?;
        ensure!(slot >= first, "Duplicate or unordered model slot");
        first = slot + 1;
        let n = r.word()? as usize;
        ensure!(
            (1..=remaining).contains(&n) && r.0.len() >= n * 64,
            "Bad forest instance count"
        );
        remaining -= n;
        let mut group = Vec::with_capacity(n);
        for _ in 0..n {
            group.push(instance(&mut r)?);
        }
        props.insert(name.clone(), group);
    }
    r.end()?;
    Ok(Layout {
        props,
        obstacles,
        fire,
        light,
    })
}
