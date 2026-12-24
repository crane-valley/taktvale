use crate::experiment::{Inputs, Subject};
use crate::gallery;
use crate::scenario::{self, ReportRenderer};
use crate::stability::{Metrics, Roi, luminance};
use crate::{
    close, digest, directory, id, local_name, look_settings, read_bytes, read_json, sha256,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufWriter, Cursor},
    path::{Path, PathBuf},
};

mod builds;
pub(super) use builds::build_stability;

const THRESHOLD: usize = 24;
const MAX_FRAMES: usize = 1800;
const MAX_RGBA_BYTES: u64 = 12 << 30;

#[derive(PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Plan {
    Shot {
        camera: String,
        tick: u32,
    },
    Album {
        tick: u32,
    },
    Clip {
        camera: String,
        first: u32,
        count: u32,
        stride: u32,
    },
}

#[derive(Deserialize)]
struct Frame {
    camera: String,
    tick: u32,
    file: String,
    lens: Value,
    pixels: Value,
    size: Option<[u32; 2]>,
}

#[derive(Deserialize)]
struct Capture {
    version: u32,
    size: [u32; 2],
    plan: Plan,
    scene_sha256: Value,
    directory_sha256: Value,
    binary: Value,
    shader: Value,
    #[serde(flatten)]
    renderer: ReportRenderer,
    look: Value,
    frames: Vec<Frame>,
}

#[derive(Clone, Copy)]
pub(super) enum Output<'a> {
    Heatmaps(&'a Path),
    Gallery(&'a Path, gallery::Labels<'a>),
}

pub(super) fn compare(
    subject: Subject,
    base: &Path,
    other: &Path,
    exact: bool,
    files: Option<Output<'_>>,
) -> Result<Value> {
    let base = directory(base)?;
    let other = directory(other)?;
    let (a, b) = (
        load(&base).context("Base capture")?,
        load(&other).context("Other capture")?,
    );
    if exact {
        crate::exact::require_split(&a.renderer.renderer).context("Base capture")?;
        crate::exact::require_split(&b.renderer.renderer).context("Other capture")?;
    }
    ensure!(
        a.size == b.size && a.plan == b.plan && a.frames.len() == b.frames.len(),
        "Capture plan, size or frame count differs"
    );
    ensure!(
        a.scene_sha256 == b.scene_sha256 && look_settings(&a.look)? == look_settings(&b.look)?,
        "Scene or look settings differ"
    );
    fn inputs(value: &Capture) -> Inputs<'_> {
        Inputs {
            directory: &value.directory_sha256,
            binary: &value.binary,
            shader: &value.shader,
            look: &value.look,
            renderer: &value.renderer,
        }
    }
    subject.check(inputs(&a), inputs(&b))?;
    let scenario = scenario::compare(&a.renderer, &b.renderer, a.size, false)?;
    matched_frames(&a, &b)?;
    let (output, labels) = match files {
        None => (None, None),
        Some(Output::Heatmaps(path)) => (Some(output_directory(path, &base, &other)?), None),
        Some(Output::Gallery(path, labels)) => {
            gallery::check_size(a.size, a.frames.len())?;
            (Some(output_directory(path, &base, &other)?), Some(labels))
        }
    };
    let is_clip = matches!(a.plan, Plan::Clip { .. });
    let [width, height] = a.size;
    let pixel_count = width as usize * height as usize;
    let mut previous_errors = if is_clip {
        vec![0_i16; pixel_count * 3]
    } else {
        Vec::new()
    };
    let mut temporal_histogram = [0; 511];
    let mut total = ImageStats::default();
    let mut worst = None;
    let mut rows = Vec::with_capacity(a.frames.len());
    for (i, (a_frame, b_frame)) in a.frames.iter().zip(&b.frames).enumerate() {
        let left = read_frame(&base, a_frame, a.size)?;
        let right = read_frame(&other, b_frame, a.size)?;
        let mut stats = ImageStats::default();
        let mut peak = Peak::default();
        let mut heatmap = output.as_ref().map(|_| Vec::with_capacity(pixel_count * 3));
        for (pixel, (left, right)) in left
            .as_chunks::<4>()
            .0
            .iter()
            .zip(right.as_chunks::<4>().0)
            .enumerate()
        {
            let mut max = 0;
            for channel in 0..3 {
                let error = i16::from(right[channel]) - i16::from(left[channel]);
                let absolute = usize::from(error.unsigned_abs());
                max = max.max(absolute);
                stats.histogram[absolute] += 1;
                if is_clip {
                    let previous = &mut previous_errors[pixel * 3 + channel];
                    if i > 0 {
                        let residual = usize::from((error - *previous).unsigned_abs());
                        temporal_histogram[residual] += 1;
                    }
                    *previous = error;
                }
            }
            peak.observe(max, pixel, left, right);
            stats.differing_pixels += u64::from(max != 0);
            stats.pixels_above_threshold += u64::from(max > THRESHOLD);
            if let Some(heatmap) = &mut heatmap {
                // Scale small differences to make isolated errors visible.
                let red = (max * 8).min(255) as u8;
                heatmap.extend_from_slice(&[red, (max * 2).min(255) as u8, 0]);
            }
        }
        total.add(&stats);
        let summary = stats.summary();
        let mae = summary["absolute_rgb"]["mae"]
            .as_f64()
            .context("Empty image")?;
        if worst.is_none_or(|(_, worst_mae)| mae > worst_mae) {
            worst = Some((i, mae));
        }
        rows.push(json!({"file":a_frame.file,"tick":a_frame.tick,"camera":a_frame.camera,"metrics":summary,"peak_pixel":peak.report(a.size[0])}));
        if let (Some(dir), Some(pixels)) = (&output, &heatmap) {
            if labels.is_some() {
                write_png(
                    &dir.join(format!("a-{i:04}.png")),
                    a.size,
                    &left,
                    png::ColorType::Rgba,
                )?;
                write_png(
                    &dir.join(format!("b-{i:04}.png")),
                    a.size,
                    &right,
                    png::ColorType::Rgba,
                )?;
                write_png(
                    &dir.join(format!("delta-{i:04}.png")),
                    a.size,
                    pixels,
                    png::ColorType::Rgb,
                )?;
            } else {
                write_png(
                    &dir.join(&a_frame.file),
                    a.size,
                    pixels,
                    png::ColorType::Rgb,
                )?;
            }
        }
    }
    let temporal = if is_clip && a.frames.len() > 1 {
        json!({"status":"compared","frame_pairs":a.frames.len()-1,
            "metric":"absolute_change_in_signed_rgb_error","absolute_rgb":summarize(&temporal_histogram)})
    } else {
        json!({"status":"not_applicable","reason":"requires a clip with multiple ordered frames"})
    };
    let provenance = |capture: &Capture, mut evidence: Value| {
        evidence["binary"] = capture.binary.clone();
        evidence["shader"] = capture.shader.clone();
        evidence["cover_shader"] = capture.look["cover_shader"].clone();
        evidence
    };
    let mut comparison = json!({
        "version":1, "comparison":"images", "status":"compared", "channel_units":"8-bit RGB code values",
        "conditions":{"size":a.size,"kind": match a.plan {
            Plan::Shot {..} => "shot", Plan::Album {..} => "album", Plan::Clip {..} => "clip",
        },"matched_frames":a.frames.len(),"scene_sha256":a.scene_sha256,"directory_sha256":a.directory_sha256,
            "renderer":scenario.conditions,"effects":a.look["effects"]},
        "provenance":{"base":provenance(&a,scenario.base),"other":provenance(&b,scenario.other)},
        "metrics":total.summary(),"temporal":temporal,"worst_frame_by_mae":rows[worst.unwrap().0],
        "frames":rows,
    });
    if exact {
        comparison["identical"] = json!(total.differing_pixels == 0);
    }
    subject.label(
        "images",
        &a.directory_sha256,
        &b.directory_sha256,
        &mut comparison,
    );
    if let Some(path) = output {
        if let Some(labels) = labels {
            comparison["gallery"] = gallery::manifest(a.frames.len(), worst.unwrap().0, labels);
        }
        let mut report = BufWriter::new(fs::File::create_new(path.join("comparison.json"))?);
        serde_json::to_writer_pretty(&mut report, &comparison)?;
        use std::io::Write;
        writeln!(report)?;
        report.flush()?;
        if let Some(labels) = labels {
            gallery::publish(
                &path,
                &comparison,
                a.size,
                worst.unwrap().0,
                subject,
                labels,
            )?;
        }
    }
    Ok(comparison)
}

fn stability_conditions(mode: Subject, a: &Capture, b: &Capture) -> Result<(Value, u32)> {
    ensure!(
        matches!(a.plan, Plan::Clip { .. })
            && a.plan == b.plan
            && a.frames.len() == b.frames.len()
            && a.frames.len() >= 2,
        "Stability requires matching clips with at least two frames"
    );
    ensure!(
        a.size.map(|n| n * 2) == b.size,
        "Reference dimensions must be exactly twice the subject"
    );
    ensure!(
        a.scene_sha256 == b.scene_sha256
            && a.binary == b.binary
            && a.shader == b.shader
            && a.look == b.look,
        "Scene, executable, shader or look evidence differs"
    );
    mode.directories(&a.directory_sha256, &b.directory_sha256)?;
    digest(&a.look["cover_shader"]).context("Missing cover shader identity")?;
    let temporal = scenario::stability(&a.renderer, &b.renderer, a.size, b.size)?;
    ensure!(
        mode == Subject::Renderer || temporal.is_null(),
        "Pack stability requires spatial rendering for both clips"
    );
    let Plan::Clip { stride, .. } = &a.plan else {
        unreachable!()
    };
    ensure!(
        temporal.is_null() || *stride <= 4,
        "Temporal clips require a stride of at most four ticks to reuse history"
    );
    matched_frames(a, b)?;
    Ok((temporal, *stride))
}

fn stability_report(a: &Capture, b: &Capture, roi: Roi, temporal: Value, stride: u32) -> Value {
    json!({
        "version":1,"status":"compared",
        "channel_units":"linear_srgb_luminance","pixel_quantile_bin_width":1./4096.,
        "conditions":{"subject_size":a.size,"reference_size":b.size,"roi":roi.coordinates(),
            "matched_frames":a.frames.len(),"camera":a.frames[0].camera,"stride":stride,
            "first_tick":a.frames[0].tick,"last_tick":a.frames.last().unwrap().tick,
            "scene_sha256":a.scene_sha256,"directory_sha256":a.directory_sha256,
            "look":a.look,"cover_shader":a.look["cover_shader"],
            "subject_temporal":temporal,"reference_temporal":null,
            "reference_filter":"2x2_box_linear_light"}
    })
}

pub(super) fn stability(
    mode: Subject,
    subject: &Path,
    reference: &Path,
    roi: Option<&std::ffi::OsStr>,
) -> Result<Value> {
    let subject = directory(subject)?;
    let reference = directory(reference)?;
    let a = load(&subject).context("Subject capture")?;
    let b = load(&reference).context("Reference capture")?;
    let (temporal, stride) = stability_conditions(mode, &a, &b)?;
    let roi = Roi::parse(roi, a.size)?;
    let mut result = Metrics::new(roi);
    for (left, right) in a.frames.iter().zip(&b.frames) {
        // The full decoded image is dropped after extracting each luma ROI.
        let left = luminance(&read_frame(&subject, left, a.size)?, a.size[0], roi, 1);
        let right = luminance(&read_frame(&reference, right, b.size)?, b.size[0], roi, 2);
        result.frame(&left, &right);
    }
    let mut comparison = stability_report(&a, &b, roi, temporal, stride);
    comparison["comparison"] = json!("stability");
    comparison["metrics"] = result.report();
    let common = &mut comparison["conditions"];
    common["subject_renderer"] = a.renderer.renderer;
    common["reference_renderer"] = b.renderer.renderer;
    common["binary"] = a.binary;
    common["shader"] = a.shader;
    mode.label(
        "stability",
        &a.directory_sha256,
        &b.directory_sha256,
        &mut comparison,
    );
    Ok(comparison)
}

fn matched_frames(a: &Capture, b: &Capture) -> Result<()> {
    for (i, (a, b)) in a.frames.iter().zip(&b.frames).enumerate() {
        ensure!(
            a.file == b.file && a.tick == b.tick && a.camera == b.camera && close(&a.lens, &b.lens),
            "Filename, tick, camera or lens differs at frame {i}"
        );
    }
    Ok(())
}

fn load(path: &Path) -> Result<Capture> {
    let report: Capture = serde_json::from_value(read_json(&path.join("creek.json"), 5 << 20)?)?;
    ensure!(report.version == 1, "Expected capture report version 1");
    let [w, h] = report.size;
    ensure!(
        matches!(
            report.size,
            [1280, 720] | [1920, 1080] | [2560, 1440] | [3840, 2160]
        ),
        "Unsupported Fir Creek capture size"
    );
    let count = report.frames.len();
    ensure!(
        (1..=MAX_FRAMES).contains(&count) && count as u64 * u64::from(w * h) * 4 <= MAX_RGBA_BYTES,
        "Too many frames or an oversized capture"
    );
    for value in [
        &report.scene_sha256,
        &report.directory_sha256,
        &report.binary,
        &report.shader,
    ] {
        digest(value)?;
    }
    ensure!(
        report
            .frames
            .iter()
            .all(|frame| frame.size.is_none_or(|size| size == report.size)),
        "Frame dimensions contradict capture size"
    );
    let scene = read_bytes(&path.join("scene.json"), 1 << 20)?;
    ensure!(
        sha256(&scene) == digest(&report.scene_sha256)?,
        "Scene file digest differs from report"
    );
    let scene: Value = serde_json::from_slice(&scene)?;
    if report.frames.iter().any(|frame| frame.camera == "walk") {
        let route_end = scene["walk"]
            .as_array()
            .and_then(|walk| walk.last())
            .and_then(|knot| knot["tick"].as_u64())
            .context("Missing walk route end")?;
        ensure!(
            report
                .frames
                .iter()
                .all(|frame| u64::from(frame.tick) <= route_end),
            "Image frame tick falls outside the walk route"
        );
    }
    let cameras = scene["cameras"]
        .as_object()
        .context("Missing scene cameras")?;
    let camera_names: BTreeSet<_> = cameras.keys().map(String::as_str).collect();
    ensure!(
        camera_names.iter().all(|name| id(name)),
        "Invalid scene camera name"
    );
    let look = look_settings(&report.look)?;
    for (file, value) in [
        ("look.json", &look["look_file"]),
        ("trees.json", &look["trees"]["sha256"]),
        ("cover.json", &look["cover"]["sha256"]),
        ("effects.json", &look["effects"]["sha256"]),
    ] {
        let recipe = read_bytes(&path.join(file), 2 << 20)?;
        ensure!(
            sha256(&recipe) == digest(value)?,
            "Look file digest differs for {file}"
        );
    }
    ensure!(
        close(
            &read_json(&path.join("wind.json"), 64 << 10)?,
            &look["wind"]
        ),
        "Wind recipe differs from report"
    );

    match &report.plan {
        Plan::Shot { camera, tick } => {
            ensure!(
                count == 1 && (camera == "walk" || camera_names.contains(camera.as_str())),
                "Unexpected shot camera or frame count"
            );
            check_frame(&report.frames[0], camera, *tick, &format!("{camera}.png"))?;
        }
        Plan::Album { tick } => {
            ensure!(
                count == camera_names.len(),
                "Album does not cover every scene camera"
            );
            for (frame, camera) in report.frames.iter().zip(camera_names) {
                check_frame(frame, camera, *tick, &format!("{camera}.png"))?;
            }
        }
        Plan::Clip {
            camera,
            first,
            count: clip_count,
            stride,
        } => {
            ensure!(
                *clip_count as usize == count
                    && (1..=600).contains(stride)
                    && (camera == "walk" || camera_names.contains(camera.as_str())),
                "Unexpected clip camera, count or stride"
            );
            for (index, frame) in report.frames.iter().enumerate() {
                let tick = first
                    .checked_add(index as u32 * stride)
                    .context("Invalid clip tick")?;
                check_frame(frame, camera, tick, &format!("frame-{index:04}.png"))?;
            }
        }
    }
    let expected: BTreeSet<_> = report
        .frames
        .iter()
        .map(|frame| frame.file.as_str())
        .collect();
    let mut found = 0;
    for (i, entry) in fs::read_dir(path)?.enumerate() {
        ensure!(
            i < MAX_FRAMES + 64,
            "Capture directory has too many entries"
        );
        let entry = entry?;
        if entry
            .path()
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            let name = entry.file_name();
            ensure!(
                name.to_str().is_some_and(|name| expected.contains(name)),
                "Unexpected PNG: {}",
                name.to_string_lossy()
            );
            found += 1;
        }
    }
    ensure!(found == count, "Missing PNG frames");
    Ok(report)
}

fn check_frame(frame: &Frame, camera: &str, tick: u32, name: &str) -> Result<()> {
    ensure!(
        id(camera)
            && tick <= 1_000_000
            && frame.file == name
            && frame.camera == camera
            && frame.tick == tick,
        "Unscheduled frame or invalid order at {name}"
    );
    digest(&frame.pixels)?;
    let lens = frame.lens.as_object().context("Missing lens")?;
    let scalar = |key: &str| {
        lens.get(key)
            .and_then(Value::as_f64)
            .is_some_and(|n| n > 0.0)
    };
    let vector = |key: &str| {
        lens.get(key)
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items.len() == 3
                    && items
                        .iter()
                        .all(|item| item.as_f64().is_some_and(f64::is_finite))
            })
    };
    ensure!(
        ["aspect", "near", "far", "focal"].into_iter().all(scalar)
            && ["eye", "forward", "right", "up"].into_iter().all(vector),
        "Invalid lens for {name}"
    );
    Ok(())
}

fn read_frame(dir: &Path, frame: &Frame, [width, height]: [u32; 2]) -> Result<Vec<u8>> {
    let path = dir.join(&frame.file);
    let len = (width * height * 4) as usize;
    let limit = len as u64 + 4_313_600;
    let mut decoder = png::Decoder::new(Cursor::new(read_bytes(&path, limit)?));
    decoder.set_limits(png::Limits { bytes: 64 << 20 });
    let mut reader = decoder
        .read_info()
        .with_context(|| format!("Reading {}", path.display()))?;
    let info = reader.info();
    ensure!(
        info.width == width
            && info.height == height
            && info.color_type == png::ColorType::Rgba
            && info.bit_depth == png::BitDepth::Eight
            && info.animation_control.is_none(),
        "Expected a single {width} x {height} RGBA frame: {}",
        path.display()
    );
    let mut pixels = vec![0; len];
    let info = reader.next_frame(&mut pixels)?;
    reader.finish()?;
    ensure!(
        info.buffer_size() == len
            && pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
            && sha256(&pixels) == digest(&frame.pixels)?,
        "Incomplete, translucent or changed PNG: {}",
        path.display()
    );
    Ok(pixels)
}

fn output_directory(path: &Path, base: &Path, other: &Path) -> Result<PathBuf> {
    let abs = std::path::absolute(path)?;
    let name = abs
        .file_name()
        .and_then(|name| name.to_str())
        .context("Expected a new comparison directory name")?;
    ensure!(
        name.len() <= 120 && local_name(name),
        "Unsafe comparison directory name"
    );
    let parent = directory(abs.parent().context("Missing output parent")?)?;
    ensure!(
        !parent.starts_with(base) && !parent.starts_with(other),
        "Comparison directory must be outside both captures"
    );
    let output = parent.join(name);
    fs::create_dir(&output)
        .with_context(|| format!("Creating fresh directory {}", output.display()))?;
    Ok(output)
}

fn write_png(
    path: &Path,
    [width, height]: [u32; 2],
    pixels: &[u8],
    color: png::ColorType,
) -> Result<()> {
    use std::io::Write;
    let mut file = BufWriter::new(fs::File::create_new(path)?);
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(color);
    if color == png::ColorType::Rgba {
        encoder.set_compression(png::Compression::Fast);
    }
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    file.flush()?;
    Ok(())
}

#[derive(Default)]
struct Peak {
    delta: usize,
    index: usize,
    base: [u8; 4],
    other: [u8; 4],
}

impl Peak {
    fn observe(&mut self, delta: usize, index: usize, base: &[u8; 4], other: &[u8; 4]) {
        if delta > self.delta {
            *self = Self {
                delta,
                index,
                base: *base,
                other: *other,
            };
        }
    }

    fn report(&self, width: u32) -> Value {
        if self.delta == 0 {
            return Value::Null;
        }
        let width = width as usize;
        json!({"x":self.index % width,"y":self.index / width,
            "max_delta":self.delta,"base_rgb":self.base[..3],"other_rgb":self.other[..3]})
    }
}

struct ImageStats {
    histogram: [u64; 256],
    differing_pixels: u64,
    pixels_above_threshold: u64,
}

impl Default for ImageStats {
    fn default() -> Self {
        Self {
            histogram: [0; 256],
            differing_pixels: 0,
            pixels_above_threshold: 0,
        }
    }
}

impl ImageStats {
    fn add(&mut self, other: &Self) {
        for (a, b) in self.histogram.iter_mut().zip(other.histogram) {
            *a += b;
        }
        self.differing_pixels += other.differing_pixels;
        self.pixels_above_threshold += other.pixels_above_threshold;
    }

    fn summary(&self) -> Value {
        let pixels = self.histogram.iter().sum::<u64>() / 3;
        json!({
            "absolute_rgb":summarize(&self.histogram), "pixels":pixels,
            "differing_pixels":self.differing_pixels, "pixels_over_24":self.pixels_above_threshold,
            "differing_pixel_fraction":self.differing_pixels as f64 / pixels as f64,
            "pixel_fraction_over_24":self.pixels_above_threshold as f64 / pixels as f64,
        })
    }
}

fn summarize(histogram: &[u64]) -> Value {
    let count = histogram.iter().sum::<u64>();
    let mut sum = 0;
    let mut sum_squared = 0;
    for (error, &frequency) in histogram.iter().enumerate() {
        let error = error as u64;
        sum += error * frequency;
        sum_squared += error * error * frequency;
    }
    let quantile = |p: u64| {
        let rank = (count * p).div_ceil(100);
        histogram
            .iter()
            .enumerate()
            .scan(0, |acc, (error, &frequency)| {
                *acc += frequency;
                Some((error, *acc))
            })
            .find_map(|(error, cumulative)| (cumulative >= rank).then_some(error))
    };
    json!({"channels":count, "mae":sum as f64 / count as f64, "rmse":(sum_squared as f64 / count as f64).sqrt(),
        "p95":quantile(95), "p99":quantile(99), "max":quantile(100)})
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn clip(size: [u32; 2], directory: &str) -> Capture {
        let frames: Vec<_> = (0..2)
            .map(|tick| {
                json!({
                    "camera":"walk","tick":tick,"file":format!("frame-{tick:04}.png"),
                    "lens":{"fov":65},"pixels":"e".repeat(64)
                })
            })
            .collect();
        serde_json::from_value(json!({
            "version":1,"size":size,"scene_sha256":"c".repeat(64),"directory_sha256":directory.repeat(64),
            "binary":"d".repeat(64),"shader":"f".repeat(64),"look":{"cover_shader":"a".repeat(64)},
            "plan":{"kind":"clip","camera":"walk","first":0,"count":2,"stride":1},"frames":frames,
            "adapter":"device",
            "renderer":{
                "implementation":"taktvale-d3d12","compiler":{"name":"offline-dxc","output":"DXIL"},
                "adapter":{"backend":"D3D12","name":"device","vendor":1,"device":2},
                "scene_msaa":4,"target":{"kind":"offscreen","format":"Rgba8UnormSrgb",
                    "srgb":true,"sample_count":1,"size":size}
            }
        })).unwrap()
    }

    #[test]
    fn pack_stability_isolates_the_archive_change() {
        let mut a = clip([1280, 720], "a");
        let mut b = clip([2560, 1440], "A");
        stability_conditions(Subject::Renderer, &a, &b).unwrap();
        assert!(stability_conditions(Subject::Pack, &a, &b).is_err());
        b.directory_sha256 = json!("b".repeat(64));
        assert!(stability_conditions(Subject::Renderer, &a, &b).is_err());
        stability_conditions(Subject::Pack, &a, &b).unwrap();
        a.renderer.renderer["temporal"] = json!("wind-v1");
        assert!(stability_conditions(Subject::Pack, &a, &b).is_err());
        let a = clip([1280, 720], "a");
        b.frames[1].lens["fov"] = json!(67);
        assert!(stability_conditions(Subject::Pack, &a, &b).is_err());
        let mut b = clip([2560, 1440], "b");
        b.frames[1].tick += 1;
        assert!(stability_conditions(Subject::Pack, &a, &b).is_err());
        b = clip([2560, 1440], "b");
        b.shader = json!("e".repeat(64));
        assert!(stability_conditions(Subject::Pack, &a, &b).is_err());
    }

    #[test]
    fn peak_reports_the_first_largest_rgb_change_in_row_order() {
        let mut p = Peak::default();
        let a = [10, 22, 30, 255];
        let b = [11, 22, 30, 255];
        let c = [10, 255, 30, 255];
        p.observe(0, 0, &a, &a);
        assert!(p.report(3).is_null());
        p.observe(1, 3, &a, &b);
        p.observe(233, 5, &a, &c);
        p.observe(233, 6, &c, &a);
        assert_eq!(
            p.report(3),
            json!({"x":2,"y":1,"max_delta":233,
            "base_rgb":[10,22,30],"other_rgb":[10,255,30]})
        );
    }
}
