//! Rebuild the shot on the CPU and compare the recorded bytes, without opening a GPU.
use super::{Plan, REQUEST_LIMIT, filename};
use crate::{Scene, Source, Take, Weather, bytes, digest};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    version: u8,
    plan_sha256: String,
    page_sha256: String,
    frames: Vec<Frame>,
    renderer: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    file: String,
    png_sha256: String,
    gpu: Value,
}

fn name(dir: &Path, leaf: &str) -> Result<String> {
    let path = dir.join(leaf);
    ensure!(
        path.symlink_metadata()
            .with_context(|| format!("Missing clip file {leaf}"))?
            .is_file(),
        "Use a regular clip file: {leaf}"
    );
    path.to_str()
        .map(str::to_string)
        .context("Expected a Unicode capture directory")
}

fn read(dir: &Path, leaf: &str, limit: usize) -> Result<Vec<u8>> {
    bytes(&name(dir, leaf)?, limit).with_context(|| format!("Cannot read clip file {leaf}"))
}

pub(crate) fn check(dir: &Path) -> Result<Value> {
    let receipt: Receipt = serde_json::from_slice(&read(dir, "report.json", 512 * 1024)?)
        .context("Incomplete clip report")?;
    ensure!(receipt.version == 1, "Unsupported clip report");
    let scene = Scene::read(&read(dir, "scene.json", 16384)?)?;
    let weather = Weather::read(&name(dir, "wind.json")?)?;
    let source = Source::Recording(name(dir, "save.json")?);
    let take = if scene.expedition {
        Take::expedition(&source)?
    } else {
        Take::load(&source)?
    };
    let plan = Plan::compile(
        &take,
        &scene,
        weather,
        &read(dir, "clip.json", REQUEST_LIMIT)?,
    )?;
    for (leaf, expected) in &plan.inputs {
        ensure!(
            &read(dir, leaf, expected.len())? == expected,
            "Clip input changed: {leaf}"
        );
    }
    let schedule = read(dir, "plan.json", 1024 * 1024)?;
    ensure!(
        schedule == serde_json::to_vec_pretty(&plan.report)?
            && digest(&schedule) == receipt.plan_sha256,
        "Clip schedule does not match the replay"
    );
    ensure!(
        digest(&read(dir, "index.html", 65536)?) == receipt.page_sha256,
        "Clip preview changed"
    );
    ensure!(
        receipt.frames.len() == plan.views.len(),
        "Wrong frame count"
    );
    ensure!(receipt.renderer.is_object(), "Missing renderer report");
    // Sequence readers may continue into a stale numbered suffix.
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let s = name.to_string_lossy().to_ascii_lowercase();
        if let Some(digits) = s
            .strip_prefix("frame-")
            .and_then(|s| s.strip_suffix(".png"))
            && digits.len() >= 4
            && digits.bytes().all(|v| v.is_ascii_digit())
        {
            let i = digits.parse::<usize>()?;
            ensure!(
                i < plan.views.len() && name.to_str() == Some(filename(i).as_str()),
                "Extra frame in clip: {s}"
            );
        }
    }
    let [w, h] = scene.size;
    let mut total = 0;
    for (i, frame) in receipt.frames.iter().enumerate() {
        let file = filename(i);
        ensure!(
            file == frame.file && frame.gpu.is_object(),
            "Unexpected record at frame {i}"
        );
        let png = read(dir, &file, (w as usize) * (h as usize) * 5 + 65536)?;
        ensure!(
            png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                && png.len() >= 33
                && png[16..20] == w.to_be_bytes()
                && png[20..24] == h.to_be_bytes()
                && png[24..26] == [8, 6]
                && digest(&png) == frame.png_sha256,
            "Clip frame differs: {file}"
        );
        total += png.len();
    }
    let mut summary = json!({"version":1,"checked_frames":plan.views.len(),"png_bytes":total,
        "anchor_boundary":plan.report["anchor_boundary"],"anchor_index":plan.report["anchor_index"],
        "fps":plan.report["clip"]["fps"],"plan_sha256":receipt.plan_sha256,
        "trace":take.local().trace});
    crate::take::describe_world(&mut summary, &take.recording);
    Ok(summary)
}
