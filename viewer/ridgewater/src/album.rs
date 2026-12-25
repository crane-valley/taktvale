//! Rebuild a field report without a graphics device. Never resolve a path
//! supplied by a manifest. Every file name follows from a validated cue.
use crate::{
    camera::{Script, brief::Brief},
    digest, read_limited,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, io::Cursor, path::Path};
use taktvale_observer::wilds::network::record::{self, Recording};
use taktvale_view::rig::Book;

mod compare;
pub(crate) mod notes;
#[cfg(test)]
mod tests;

pub(crate) fn image_name(index: usize, tick: u32) -> String {
    format!("view-{:02}-{tick:05}.png", index + 1)
}

fn metadata(path: &Path) -> Result<fs::Metadata> {
    let info = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            info.file_attributes() & 0x400 == 0,
            "Unexpected reparse point"
        );
    }
    Ok(info)
}
fn member(root: &Path, name: &str, limit: usize) -> Result<Vec<u8>> {
    let file = root.join(name);
    ensure!(
        metadata(&file)
            .with_context(|| format!("Missing {name}"))?
            .is_file(),
        "Expected a regular {name}"
    );
    read_limited(&file, limit).with_context(|| format!("Reading {name}"))
}

fn pixels(raw: &[u8], size: [u32; 2]) -> Result<String> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(raw),
        png::Limits {
            bytes: 48 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    ensure!(
        [info.width, info.height] == size
            && info.animation_control.is_none()
            && !info.interlaced
            && info.bit_depth == png::BitDepth::Eight
            && info.color_type == png::ColorType::Rgba
            && info.srgb == Some(png::SrgbRenderingIntent::Perceptual),
        "Expected the declared size and a single RGBA8 sRGB image"
    );
    let n = (size[0] * size[1] * 4) as usize;
    ensure!(
        reader.output_buffer_size() == Some(n),
        "Unexpected pixel count"
    );
    let mut rgba = vec![0; n];
    let frame = reader.next_frame(&mut rgba)?;
    ensure!(frame.buffer_size() == n, "Incomplete image");
    reader.finish()?;
    Ok(digest(&rgba))
}

fn hex(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    })
}

// JSON preserves the integer simulation exactly. Compare parameters at the
// precision used by the lens, allowing small math-library drift only for
// reconstructed float measurements.
fn equivalent(a: &Value, b: &Value, derived: bool) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() && y.is_f64() => {
            let x = x.as_f64().unwrap() as f32;
            let y = y.as_f64().unwrap() as f32;
            x == y || (derived && (x - y).abs() <= 2.0e-5f32)
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(u, v)| equivalent(u, v, derived))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, u)| y.get(k).is_some_and(|v| equivalent(u, v, derived)))
        }
        _ => a == b,
    }
}

struct Album {
    manifest: Value,
    script: Script,
    frames: Vec<Value>,
    assignment: Option<Value>,
}

fn read(root: &Path, brief: Option<&Brief>) -> Result<Album> {
    ensure!(metadata(root)?.is_dir(), "Choose an album directory");
    let manifest: Value = serde_json::from_slice(&member(root, "manifest.json", 256 * 1024)?)?;
    ensure!(
        manifest["version"] == 1 || manifest["version"] == 2,
        "Unknown album version"
    );
    let raw = member(root, "route.rwv", record::MAX_BYTES)?;
    ensure!(
        manifest["sha256"] == digest(&raw),
        "Observation digest mismatch"
    );
    let film = Recording::read(&raw)?;
    ensure!(
        manifest["record"] == film.summary(),
        "Observation summary mismatch"
    );
    film.verify()?;
    let script = Script::read(&film, &member(root, "camera.json", 16 * 1024)?)?;
    ensure!(
        equivalent(&serde_json::to_value(&script)?, &manifest["camera"], false),
        "Camera mismatch"
    );
    let rows = manifest["frames"].as_array().context("Missing frames")?;
    let passes = manifest["passes"].as_array().context("Missing passes")?;
    ensure!(rows.len() == script.cues.len(), "Wrong frame count");
    let debug = manifest["debug"].as_bool().context("Missing debug flag")?;
    ensure!(
        hex(&manifest["executable_sha256"])
            && manifest["shader"]["algorithm"] == "BLAKE3-256"
            && hex(&manifest["shader"]["digest"]),
        "Invalid build identifiers"
    );
    let art = Book::travellers()?;
    let mut prior = None;
    let mut pass_count = 0;
    for (i, (cue, row)) in script.cues.iter().zip(rows).enumerate() {
        let name = image_name(i, cue.tick);
        ensure!(row["file"] == name, "Unexpected file for view {}", i + 1);
        let image = script.frame(&film, cue, &art)?;
        let expected = image.report.as_object().unwrap();
        for (k, v) in expected {
            ensure!(
                row.get(k).is_some_and(|r| equivalent(v, r, true)),
                "Divergent /frames/{i}/{k}"
            );
        }
        if prior != Some(image.chart) {
            let pass = passes.get(pass_count).context("Missing district")?;
            ensure!(
                pass["origin_m"] == image.report["origin_m"]
                    && pass["warnings"] == 0
                    && pass["device"]["backend"] == "D3D12"
                    && pass["device"]["stage_samples"] == script.samples
                    && pass["device"]["validation"] == if debug { "Debug" } else { "Off" },
                "Unexpected stage at /passes/{pass_count}"
            );
            ensure!(
                pass["world_vertices"] == image.chart.district()?.count(),
                "Wrong geometry size at /passes/{pass_count}"
            );
            prior = Some(image.chart);
            pass_count += 1;
        }
        ensure!(
            row["pass"] == pass_count - 1
                && row["ground_contacts"] == image.models.feet.len().min(16),
            "Wrong district or contacts at /frames/{i}"
        );
        for stage in ["pose", "shadow", "scene", "resolve"] {
            ensure!(
                row["gpu_ns"][stage].is_u64(),
                "Invalid timing at /frames/{i}/gpu_ns/{stage}"
            );
        }
        let file = member(root, &name, 40 * 1024 * 1024)?;
        ensure!(
            row["png_sha256"] == digest(&file),
            "PNG digest mismatch for {name}"
        );
        let actual = pixels(&file, script.size).with_context(|| format!("Decoding {name}"))?;
        ensure!(row["rgba_sha256"] == actual, "Pixel mismatch for {name}");
    }
    ensure!(passes.len() == pass_count, "Unexpected district count");
    ensure!(
        notes::markdown(&film, &script, rows)?.as_bytes() == member(root, "REPORT.md", 32 * 1024)?,
        "Report mismatch"
    );
    if manifest["version"] == 2 {
        ensure!(
            notes::folio(&film, &script, rows)?.as_bytes()
                == member(root, "index.html", 64 * 1024)?,
            "Album page mismatch"
        );
    }
    let mut assignment = None;
    if manifest.get("brief_sha256").is_some() || manifest.get("assignment").is_some() {
        let source = member(root, "brief.json", 4096)?;
        ensure!(
            manifest["version"] == 2 && manifest["brief_sha256"] == digest(&source),
            "Brief digest mismatch"
        );
        let matched = Brief::read(&source)?.check(&film, &script, rows)?;
        ensure!(manifest["assignment"] == matched, "Assignment mismatch");
        assignment = Some(matched);
    }
    if let Some(b) = brief {
        assignment = Some(b.check(&film, &script, rows)?);
    }
    Ok(Album {
        frames: rows.clone(),
        manifest,
        script,
        assignment,
    })
}

pub(crate) fn audit(root: &Path, brief: Option<&Brief>) -> Result<Value> {
    let album = read(root, brief)?;
    let m = &album.manifest;
    Ok(
        json!({"ok":true,"version":m["version"],"record":m["record"],"frames":album.frames.len(),"passes":m["passes"].as_array().unwrap().len(),
        "verified_pixels":u64::from(album.script.size[0])*u64::from(album.script.size[1])*album.frames.len() as u64,
        "verified_against_plan":true,"assignment":album.assignment}),
    )
}

pub(crate) fn compare(a: &Path, b: &Path) -> Result<Value> {
    let left = read(a, None).context("Original album")?;
    let right = read(b, None).context("New album")?;
    compare::compare(&left, &right)
}
