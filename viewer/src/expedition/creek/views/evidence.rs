//! Recompute the comparison from recorded data without loading a pack or a renderer.
use super::{Frame, Plan, Scene};
use crate::{capture, creek::scene::vec3, look};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Image {
    pub file: String,
    pub pixels: String,
    pub draw_and_readback_us: u64,
    pub previous_camera_accepted: bool,
    pub wind: Value,
    pub particles: Value,
    pub allocations: Value,
}

#[derive(Serialize)]
struct Delta {
    different_pixels: usize,
    max_channel: u8,
    mean_absolute_rgb: f64,
    within_budget: bool,
}

fn delta(a: &[u8], b: &[u8]) -> Delta {
    let (mut total, mut changed, mut max) = (0u64, 0, 0u8);
    for (l, r) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let mut worst = 0;
        for i in 0..3 {
            let d = l[i].abs_diff(r[i]);
            worst = worst.max(d);
            total += u64::from(d);
        }
        max = max.max(worst);
        changed += usize::from(worst != 0);
    }
    let pixels = a.len() / 4;
    Delta {
        different_pixels: changed,
        max_channel: max,
        mean_absolute_rgb: total as f64 / (3 * pixels) as f64,
        within_budget: max <= 1 && changed * 1000 <= pixels,
    }
}

fn motion(prev: Option<&Frame>, step: &Frame) -> Result<Value> {
    let Some(old) = prev else {
        return Ok(Value::Null);
    };
    let at = vec3(step.resolved.aim);
    let projected = |s: &Frame| -> Result<_> { Ok(s.resolved.lens(16. / 9.)?.project(at)) };
    let displacement = projected(old)?
        .zip(projected(step)?)
        .map(|((x, y), (u, v))| [x - u, y - v]);
    Ok(json!({
        "region_crossed":old.eye_region!=step.eye_region,
        "origin_changed":old.snapshot.origin!=step.snapshot.origin,
        "unchanged_pose":old.eye==step.eye && old.aim==step.aim,
        "aim_previous_minus_current_uv":displacement,
    }))
}

fn continuity(old: Option<&Frame>, step: &Frame, accepted: bool) -> bool {
    let Some(prev) = old else { return !accepted };
    if step.cut || step.tick < prev.tick {
        return !accepted;
    }
    // A new observer origin alone cannot invalidate a stationary view.
    if step.tick == prev.tick && step.eye == prev.eye && step.aim == prev.aim {
        return accepted;
    }
    true
}

pub(super) fn page(encoded: &str) -> String {
    include_str!("pair.html").replacen("__VIEW_DATA__", &encoded.replace('<', "\\u003c"), 1)
}

pub(super) fn dimensions(size: [u32; 2]) -> Result<()> {
    ensure!(
        matches!(size, [1280, 720] | [1920, 1080]),
        "Use hd or 1080 for two independent views"
    );
    Ok(())
}

pub(super) struct Comparison<'a> {
    pub dir: &'a Path,
    pub size: [u32; 2],
    pub frames: &'a [Vec<Frame>; 2],
}

impl Comparison<'_> {
    pub fn row(&self, lane: usize, i: usize, local: &Image, observed: &Image) -> Result<Value> {
        let step = &self.frames[lane][i];
        let old = i.checked_sub(1).map(|n| &self.frames[lane][n]);
        let read = |img: &Image, kind: &str| {
            let file = format!("{kind}-{lane}-{i:02}.png");
            ensure!(img.file == file, "Unexpected name for {file}");
            let path = self.dir.join(&file);
            ensure!(
                look::metadata(&path)?.is_some_and(|m| m.is_file()),
                "Expected a regular image"
            );
            ensure!(
                img.wind.is_object()
                    && img.particles.is_object()
                    && img.allocations["mesh"]["previous_camera_accepted"]
                        == img.previous_camera_accepted,
                "Missing or inconsistent frame measurements"
            );
            capture::read_pixels(&path, &json!(img.pixels), self.size)
        };
        let difference = delta(&read(local, "local")?, &read(observed, "world")?);
        let same_history = observed.previous_camera_accepted == local.previous_camera_accepted
            && continuity(old, step, observed.previous_camera_accepted);
        let same_effects = local.wind == observed.wind && local.particles == observed.particles;
        let ok = difference.within_budget && same_history && same_effects;
        Ok(json!({
            "view":lane,"frame":i,"camera":step,"motion":motion(old,step)?,
            "isolated":local,"paired":observed,"delta":difference,"same_effects":same_effects,
            "history_ok":same_history,"ok":ok
        }))
    }

    pub fn summary(&self, rows: &[Value]) -> Value {
        json!({"version":1,"ok":rows.iter().all(|v|v["ok"]==true),"size":self.size,"view_count":2,
            "rows":rows.len(),"exact":rows.iter().filter(|v|v["delta"]["different_pixels"]==0).count(),
            "camera_matches":rows.iter().filter(|v|v["history_ok"]==true).count(),
            "effect_matches":rows.iter().filter(|v|v["same_effects"]==true).count()})
    }
}

// Only decimal readings can differ by floating-point parsing noise. In
// particular, keep integers, filenames, booleans and absent motions exact.
fn same(recorded: &Value, expected: &Value) -> bool {
    if recorded == expected {
        return true;
    }
    match (recorded, expected) {
        (Value::Number(a), Value::Number(b)) if a.is_f64() && b.is_f64() => a
            .as_f64()
            .zip(b.as_f64())
            .is_some_and(|(x, y)| (x - y).abs() <= 1e-12),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, x)| b.get(k).is_some_and(|y| same(x, y)))
        }
        _ => false,
    }
}

pub(in crate::creek) fn verify(dir: &Path) -> Result<()> {
    ensure!(
        look::metadata(dir)?.is_some_and(|m| m.is_dir()),
        "Expected a view folder"
    );
    let raw = look::read_regular(&dir.join("views.json"), 2 << 20)?;
    let report: Value = serde_json::from_slice(&raw)?;
    let size: [u32; 2] = serde_json::from_value(report["summary"]["size"].clone())?;
    dimensions(size)?;
    let scene = Scene::read(Some(&dir.join("scene.json")))?;
    let plan = Plan::read(&dir.join("plan.json"))?;
    ensure!(
        report["scene_sha256"] == scene.digest()?
            && report["plan"] == json!(plan)
            && same(&report["exposure"], &json!(scene.sky.exposure)),
        "Scene or observer plan changed"
    );
    ensure!(look::verify(dir, &report["look"])?, "Missing look");
    for key in ["directory_sha256", "binary", "shader"] {
        ensure!(
            report[key]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid {key} record"
        );
    }
    ensure!(
        report["renderer"]["implementation"] == "taktvale-d3d12"
            && report["renderer"]["temporal"] == "wind-v1",
        "Unexpected view renderer"
    );
    let frames = plan.resolve(&scene)?;
    let comparison = Comparison {
        dir,
        size,
        frames: &frames,
    };
    let stored = report["frames"].as_array().context("Missing view rows")?;
    ensure!(stored.len() == frames[0].len() * 2, "Unexpected row count");
    let mut images = 0;
    for entry in fs::read_dir(dir)? {
        if entry?
            .path()
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("png"))
        {
            images += 1;
        }
    }
    ensure!(images == stored.len() * 2, "Unexpected number of PNG files");
    for (k, row) in stored.iter().enumerate() {
        let i = k / 2;
        let lane = (i + k) % 2;
        let local: Image = serde_json::from_value(row["isolated"].clone())?;
        let observed: Image = serde_json::from_value(row["paired"].clone())?;
        let expected = comparison.row(lane, i, &local, &observed)?;
        ensure!(
            same(row, &expected),
            "Comparison changed in view {lane}, frame {i}"
        );
    }
    let summary = comparison.summary(stored);
    ensure!(report["summary"] == summary, "View summary changed");
    let html = look::read_regular(&dir.join("index.html"), 3 << 20)?;
    ensure!(
        html == page(std::str::from_utf8(&raw)?).as_bytes(),
        "Gallery differs from the recorded comparison"
    );
    println!("{summary}");
    ensure!(
        summary["ok"] == true,
        "The recording contains a failed comparison"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tolerate_decimal_roundtrips_without_weakening_integer_or_decision_checks() {
        let sample = json!({"grid":(1_i64<<49)-7,"name":"a.png","flags":[true,null],"metric":1.25});
        let mut quote = sample.clone();
        quote["metric"] = json!(1.25 + f64::EPSILON);
        assert!(same(&sample, &quote));
        for (key, value) in [
            ("grid", json!((1_i64 << 49) - 8)),
            ("name", json!("b.png")),
            ("flags", json!([false, null])),
            ("metric", json!(1.250001)),
        ] {
            let mut changed = quote.clone();
            changed[key] = value;
            assert!(!same(&sample, &changed));
        }
    }

    #[test]
    fn one_code_in_at_most_one_pixel_in_a_thousand() {
        let src = vec![255; 4000];
        let mut b = src.clone();
        b[0] = 254;
        assert!(delta(&src, &b).within_budget);
        b[5] = 254;
        assert!(!delta(&src, &b).within_budget);
        b[5] = 255;
        b[0] = 253;
        assert!(!delta(&src, &b).within_budget);
    }
}
