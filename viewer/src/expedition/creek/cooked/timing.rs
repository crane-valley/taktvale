//! CPU-only paired measurement. The untimed pair checks complete readback equivalence.
use super::{Input, Pack, Site, metadata};
use crate::{
    creek::{Scene, ground::Geometry},
    lighting,
    particles::{self, Recipe},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{hint::black_box, path::Path, time::Instant};

struct Sample {
    site: Site,
    effects: Option<Recipe>,
    geometry: Geometry,
    times: Value,
}
fn sample(pack: &Path, input: impl FnOnce() -> Result<Input>) -> Result<Sample> {
    let start = Instant::now();
    let source = input()?;
    let read = start.elapsed().as_nanos();
    let directory = Pack::open(pack)?;
    let index = start.elapsed().as_nanos();
    let (site, effects) = source.assemble(directory)?;
    let assembled = start.elapsed().as_nanos();
    let geometry = site.terrain(lighting::get().lean)?;
    black_box((&site, &effects, &geometry));
    let done = start.elapsed().as_nanos();
    Ok(Sample {
        site,
        effects,
        geometry,
        times: json!({
            "input":read,"index":index-read,"layout":assembled-index,"terrain":done-assembled,"total":done
        }),
    })
}

pub(in crate::creek) fn compare(
    scene: Option<&Path>,
    source_pack: &str,
    cooked_pack: &str,
    path: &str,
    hash: &str,
    pairs: u32,
) -> Result<()> {
    ensure!((1..=32).contains(&pairs), "Choose 1 to 32 pairs");
    let source = || sample(Path::new(source_pack), || Ok(Scene::read(scene)?.into()));
    let cooked = || {
        sample(Path::new(cooked_pack), || {
            Input::open(Path::new(path), hash)
        })
    };
    let mut report = {
        let a = source()?;
        let b = cooked()?;
        ensure!(
            serde_json::to_vec(&a.site.pack.index)? == serde_json::to_vec(&b.site.pack.index)?,
            "Different pack contents"
        );
        let recipe = b.effects.as_ref().expect("cooked input has effects");
        ensure!(
            metadata(&a.site, particles::get())? == metadata(&b.site, recipe)?,
            "Different settings, effects or layout"
        );
        ensure!(
            a.geometry.bytes == b.geometry.bytes && a.geometry.indices == b.geometry.indices,
            "Different terrain upload"
        );
        json!({"source_directory":a.site.pack.digest,"cooked_directory":b.site.pack.digest,
            "manifest_blake3_256":hash,"instances":a.site.count(),"obstacles":a.site.obstacles.len(),
            "terrain_vertex_bytes":a.geometry.bytes.len(),"indices":a.geometry.indices.len(),
            "quality":if lighting::get().lean {"lean"}else{"full"},
            "unit":"ns","gpu":false,"effects_selected_before_timing":true})
    };
    let mut samples = Vec::new();
    for i in 0..pairs {
        let first = i % 2 == 0;
        let (a, b) = if first {
            let a = source()?.times;
            (a, cooked()?.times)
        } else {
            let b = cooked()?.times;
            (source()?.times, b)
        };
        samples.push(json!({"source_first":first,"source":a,"cooked":b}));
    }
    report["pairs"] = Value::Array(samples);
    println!("{report}");
    Ok(())
}
