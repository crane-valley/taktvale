use crate::experiment::{Inputs, Subject};
use crate::scenario::{self, ReportRenderer};
use crate::{close, digest, id, look_settings, read_json};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const CPU_COLUMNS: [&str; 9] = [
    "prepare",
    "slot_wait",
    "interval",
    "acquire",
    "encode",
    "submit",
    "present",
    "completion_wait",
    "frame",
];

#[derive(Deserialize)]
struct Trace {
    format: u32,
    path: String,
    requested_frames: usize,
    frames: usize,
    camera: String,
    directory_sha256: Value,
    scene: Value,
    look: Value,
    binary: Value,
    shader: Value,
    #[serde(flatten)]
    renderer: ReportRenderer,
    acquire_skips: u32,
    timestamps: String,
    valid_gpu_frames: usize,
    gpu_columns: Vec<String>,
    triangle_columns: Option<Vec<String>>,
    samples: Vec<Sample>,
    warmup: Sample,
}

#[derive(Deserialize)]
struct Sample {
    tick: u32,
    size: [u32; 2],
    eye: [f32; 3],
    forward: [f32; 3],
    focal: f32,
    fps_limit: Option<u16>,
    paused: bool,
    light: u8,
    gi: u8,
    bounces: u8,
    levels: u8,
    reflections: String,
    post: String,
    cpu_ns: BTreeMap<String, Option<u64>>,
    gpu_ns: Option<Vec<u64>>,
    triangles: Option<Vec<u64>>,
}

pub(super) fn compare(subject: Subject, base: &Path, other: &Path) -> Result<Value> {
    let base = read_json(base, 12 << 20)?;
    let other = read_json(other, 12 << 20)?;
    for (label, trace) in [("base", &base), ("other", &other)] {
        ensure!(
            trace["path"] != "window",
            "{label} is a window time series. Its input and frame cadence do not align to the deterministic offscreen tick schedule."
        );
    }
    for key in ["omitted", "present_mode"] {
        ensure!(
            base.get(key).is_some() && base.get(key) == other.get(key),
            "Timing condition differs or is absent: {key}"
        );
    }
    ensure!(
        base["present_mode"].is_null(),
        "Offscreen traces must not present"
    );
    let a = parse(&base).context("Base trace")?;
    let b = parse(&other).context("Other trace")?;
    ensure!(
        a.path == b.path
            && a.frames == b.frames
            && a.camera == b.camera
            && a.timestamps == b.timestamps,
        "Trace path, frame count, camera or timestamp setting differs"
    );
    ensure!(
        a.scene == b.scene && look_settings(&a.look)? == look_settings(&b.look)?,
        "Scene or look settings differ"
    );
    fn inputs(value: &Trace) -> Inputs<'_> {
        Inputs {
            directory: &value.directory_sha256,
            binary: &value.binary,
            shader: &value.shader,
            look: &value.look,
            renderer: &value.renderer,
        }
    }
    subject.check(inputs(&a), inputs(&b))?;
    if subject == Subject::Pack {
        ensure!(
            a.gpu_columns == b.gpu_columns
                && a.triangle_columns == b.triangle_columns
                && base["period_ns"] == other["period_ns"],
            "Pack comparisons require the same pass layout and timestamp period"
        );
    }
    ensure!(
        match_sample(&a.warmup, &b.warmup),
        "Warm-up camera, size or settings differ"
    );
    let scenario = scenario::compare(&a.renderer, &b.renderer, a.warmup.size, true)?;
    for (index, (a, b)) in a.samples.iter().zip(&b.samples).enumerate() {
        ensure!(
            match_sample(a, b),
            "Camera, tick, size or settings differ at sample {index}"
        );
    }
    let mut cpu = BTreeMap::new();
    for key in CPU_COLUMNS {
        let a = a.samples.iter().filter_map(|row| row.cpu_ns[key]).collect();
        let b = b.samples.iter().filter_map(|row| row.cpu_ns[key]).collect();
        cpu.insert(key, compare_series(a, b)?);
    }
    let passes_a: BTreeSet<_> = a.gpu_columns.iter().collect();
    let passes_b: BTreeSet<_> = b.gpu_columns.iter().collect();
    let mut gpu = BTreeMap::new();
    if a.timestamps == "available" {
        for name in passes_a.intersection(&passes_b) {
            let series = |trace: &Trace| {
                let index = trace
                    .gpu_columns
                    .iter()
                    .position(|key| key == *name)
                    .unwrap();
                trace
                    .samples
                    .iter()
                    .map(|row| row.gpu_ns.as_ref().unwrap()[index])
                    .collect()
            };
            gpu.insert(*name, compare_series(series(&a), series(&b))?);
        }
    }
    let workload = triangle_workload(&a, &b)?;
    let provenance = |raw: &Value, mut evidence: Value| {
        evidence["binary"] = raw["binary"].clone();
        evidence["shader"] = raw["shader"].clone();
        evidence["cover_shader"] = raw["look"]["cover_shader"].clone();
        evidence["gpu_timestamp_period_ns"] = raw["period_ns"].clone();
        evidence
    };
    let mut comparison = json!({
        "version":1, "comparison":"timing", "status":"compared",
        "units":"nanoseconds", "change":"other_minus_base", "quantiles":"nearest_rank",
        "conditions":{"path":a.path,"camera":a.camera,"size":a.samples[0].size,
            "matched_samples":a.frames,"scene_sha256":a.scene["scene_sha256"],
            "directory_sha256":a.directory_sha256,"omitted":base["omitted"],"timestamps":a.timestamps,
            "renderer":scenario.conditions,"effects":a.look["effects"]},
        "provenance":{"base":provenance(&base,scenario.base),"other":provenance(&other,scenario.other),
            "driver_fields":scenario.conditions["driver_fields"]},
        "workload":workload, "cpu":cpu, "gpu":gpu,
        "gpu_passes_only_in_base":passes_a.difference(&passes_b).collect::<Vec<_>>(),
        "gpu_passes_only_in_other":passes_b.difference(&passes_a).collect::<Vec<_>>(),
    });
    subject.label(
        "timing",
        &a.directory_sha256,
        &b.directory_sha256,
        &mut comparison,
    );
    Ok(comparison)
}

fn parse(raw: &Value) -> Result<Trace> {
    let trace: Trace = serde_json::from_value(raw.clone())?;
    ensure!(
        trace.format == 1 && matches!(trace.path.as_str(), "serial" | "queued"),
        "Expected a format-1 offscreen trace"
    );
    ensure!(
        (16..=3600).contains(&trace.frames)
            && trace.frames == trace.requested_frames
            && trace.samples.len() == trace.frames
            && trace.acquire_skips == 0,
        "Missing, extra or skipped samples"
    );
    ensure!(id(&trace.camera), "Invalid camera name");
    for value in [
        &trace.directory_sha256,
        &trace.scene["scene_sha256"],
        &trace.binary,
        &trace.shader,
    ] {
        digest(value)?;
    }
    ensure!(
        raw["effects"].is_null() || raw["effects"] == trace.look["effects"],
        "Trace effect identity contradicts look"
    );
    let available = trace.timestamps == "available";
    ensure!(
        available || matches!(trace.timestamps.as_str(), "disabled" | "unsupported"),
        "Invalid timestamp status"
    );
    ensure!(
        trace.valid_gpu_frames == if available { trace.frames } else { 0 },
        "Invalid GPU frame count"
    );
    if available {
        ensure!(
            raw["period_ns"].as_f64().is_some_and(|period| period > 0.0),
            "Missing or invalid GPU timestamp period"
        );
    }
    let passes: BTreeSet<_> = trace.gpu_columns.iter().collect();
    ensure!(
        passes.len() <= 64
            && passes.len() == trace.gpu_columns.len()
            && passes.iter().any(|key| key.as_str() == "total")
            && passes.iter().all(|key| !key.is_empty()
                && key.len() <= 48
                && key
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')),
        "Invalid or duplicate GPU pass labels"
    );
    if let Some(columns) = &trace.triangle_columns {
        let distinct: BTreeSet<_> = columns.iter().collect();
        ensure!(
            !columns.is_empty()
                && columns.len() <= 64
                && distinct.len() == columns.len()
                && columns.iter().all(|key| id(&key.replace('_', "-"))),
            "Invalid or duplicate triangle pass labels"
        );
    }
    let end = trace.scene["end"]
        .as_u64()
        .filter(|&end| (1..=1_000_000).contains(&end))
        .context("Invalid scene route length")?;
    let size = trace.warmup.size;
    ensure!(
        size.iter().all(|&value| (1..=4096).contains(&value)),
        "Invalid render size"
    );
    ensure!(
        raw["size"].is_null() || raw["size"] == json!(size),
        "Trace dimensions contradict effective sample size"
    );
    for (i, row) in std::iter::once(&trace.warmup)
        .chain(&trace.samples)
        .enumerate()
    {
        let tick = i.saturating_sub(1) as u64 * end / (trace.frames - 1) as u64;
        ensure!(
            u64::from(row.tick) == tick
                && row.size == size
                && !row.paused
                && row.fps_limit.is_none(),
            "Invalid offscreen sample schedule at row {i}"
        );
        ensure!(
            row.focal.is_finite()
                && row.focal > 0.0
                && row
                    .eye
                    .iter()
                    .chain(&row.forward)
                    .all(|point| point.is_finite()),
            "Invalid camera at row {i}"
        );
        for key in CPU_COLUMNS {
            let duration = row
                .cpu_ns
                .get(key)
                .with_context(|| format!("Missing CPU metric {key} at row {i}"))?;
            ensure!(
                duration.is_some() == (key != "interval" || i > 1),
                "Incomplete CPU timing {key} at row {i}"
            );
        }
        ensure!(
            row.gpu_ns.as_ref().map(Vec::len) == available.then_some(passes.len()),
            "Incomplete GPU timestamps at row {i}"
        );
        if let Some(triangles) = &row.triangles {
            ensure!(
                trace
                    .triangle_columns
                    .as_ref()
                    .is_some_and(|columns| columns.len() == triangles.len()),
                "Malformed triangle workload at row {i}"
            );
        }
    }
    ensure!(
        match_sample(&trace.warmup, &trace.samples[0]),
        "Warm-up differs from the first sample"
    );
    Ok(trace)
}

fn match_sample(a: &Sample, b: &Sample) -> bool {
    a.tick == b.tick
        && a.size == b.size
        && a.fps_limit == b.fps_limit
        && a.paused == b.paused
        && a.light == b.light
        && a.gi == b.gi
        && a.bounces == b.bounces
        && a.levels == b.levels
        && a.reflections == b.reflections
        && a.post == b.post
        && close(
            &json!([a.eye, a.forward, a.focal]),
            &json!([b.eye, b.forward, b.focal]),
        )
}

fn triangle_workload(a: &Trace, b: &Trace) -> Result<Value> {
    let (Some(base), Some(other)) = (&a.triangle_columns, &b.triangle_columns) else {
        return Ok(
            json!({"status":"unavailable", "base_columns":a.triangle_columns, "other_columns":b.triangle_columns}),
        );
    };
    let (base_labels, other_labels): (BTreeSet<_>, BTreeSet<_>) =
        (base.iter().collect(), other.iter().collect());
    let mut passes = BTreeMap::new();
    let mut any_difference = false;
    let mut coverage_complete = base_labels == other_labels;
    for key in base_labels.intersection(&other_labels) {
        let i = base.iter().position(|name| name == *key).unwrap();
        let j = other.iter().position(|name| name == *key).unwrap();
        let mut base_total = 0u64;
        let mut other_total = 0u64;
        let mut pairs = 0;
        let mut changed = 0;
        let mut first_difference = None;
        for (index, (a, b)) in a.samples.iter().zip(&b.samples).enumerate() {
            let (Some(left), Some(right)) = (&a.triangles, &b.triangles) else {
                continue;
            };
            let (left, right) = (left[i], right[j]);
            base_total = base_total
                .checked_add(left)
                .context("Triangle total overflow")?;
            other_total = other_total
                .checked_add(right)
                .context("Triangle total overflow")?;
            pairs += 1;
            if left != right {
                changed += 1;
                first_difference.get_or_insert_with(
                    || json!({"sample":index,"tick":a.tick,"base":left,"other":right}),
                );
            }
        }
        coverage_complete &= pairs == a.frames;
        any_difference |= changed != 0;
        passes.insert(*key, json!({
            "paired_samples":pairs, "different_samples":changed,
            "base_total":(pairs != 0).then_some(base_total), "other_total":(pairs != 0).then_some(other_total),
            "first_difference":first_difference,
        }));
    }
    Ok(json!({
        "status":if any_difference {"different"} else if coverage_complete {"matched"} else {"incomplete"},
        "passes":passes,
        "passes_only_in_base":base_labels.difference(&other_labels).collect::<Vec<_>>(),
        "passes_only_in_other":other_labels.difference(&base_labels).collect::<Vec<_>>(),
    }))
}

fn compare_series(mut a: Vec<u64>, mut b: Vec<u64>) -> Result<Value> {
    ensure!(
        !a.is_empty() && a.len() == b.len(),
        "Unpaired timing samples"
    );
    ensure!(
        a.iter().chain(&b).all(|time| *time <= i64::MAX as u64),
        "Out-of-range timing duration"
    );
    let mut paired: Vec<_> = a
        .iter()
        .zip(&b)
        .map(|(&base, &other)| other as i64 - base as i64)
        .collect();
    paired.sort_unstable();
    a.sort_unstable();
    b.sort_unstable();
    let q = |p: usize| {
        let index = (a.len() * p).div_ceil(100) - 1;
        let (base, other) = (a[index], b[index]);
        let delta = other as i64 - base as i64;
        json!({"base_ns":base,"other_ns":other,"delta_ns":delta,
            "change_percent":(base != 0).then(|| (other as f64 / base as f64 - 1.0) * 100.0)})
    };
    let paired_quantile = |p: usize| paired[(paired.len() * p).div_ceil(100) - 1];
    Ok(
        json!({"samples":a.len(),"p50":q(50),"p95":q(95),"p99":q(99),
        "paired_delta_ns":{"p50":paired_quantile(50),"p95":paired_quantile(95),"p99":paired_quantile(99)}}),
    )
}
