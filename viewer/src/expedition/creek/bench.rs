use super::*;
use std::time::Instant;

pub enum Run {
    First { opened: Instant, late_device: bool },
    Route(u32),
}

pub fn measure(
    scene: cooked::Input,
    pack: &str,
    size: [u32; 2],
    run: Run,
    mut backend: Selection,
) -> Result<()> {
    if let Run::Route(frames) = run {
        ensure!((16..=3600).contains(&frames), "Choose 16 to 3600 frames");
    }
    let late = matches!(
        run,
        Run::First {
            late_device: true,
            ..
        }
    );
    if late {
        #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
        ensure!(
            backend.native.is_some(),
            "Late device selection requires native D3D12"
        );
        #[cfg(not(all(windows, target_arch = "x86_64", feature = "native-forest")))]
        anyhow::bail!("Late device selection requires native D3D12");
    }
    let start = Instant::now();
    let site = load(scene, pack, (!late).then_some(&mut backend))?;
    let loaded = Instant::now();
    let mesh = geometry(&site, backend, true, site.view("walk", 0)?);
    let gpu = Client::camera(&mesh, size, true)?;
    let prepared = Instant::now();
    let ready = prepared.duration_since(start).as_millis();
    let draw = |tick: u32| -> Result<u64> {
        let at = Instant::now();
        let shot = site.view("walk", tick)?;
        let lens = shot.lens(gpu.aspect())?;
        let moving = animate(&site, tick, shot.focus());
        gpu.render_and_wait(&frame(&moving, lens, tick))?;
        Ok(at.elapsed().as_nanos() as u64)
    };
    let first = draw(0)?;
    let frames = match run {
        Run::First {
            opened,
            late_device,
        } => {
            let done = opened.elapsed();
            return output(
                json!({
                    "command":"startup","gpu":gpu.name(),"size":size,"renderer":gpu.comparison(),
                    "cooked":site.cooked.is_some(),"end":gpu.page_stats(),
                    "late_device":late_device,"material_load":gpu.material_load(),
                    "elapsed_ns":{
                        "input":start.duration_since(opened).as_nanos(),
                        "site":loaded.duration_since(start).as_nanos(),
                        "renderer":prepared.duration_since(loaded).as_nanos(),
                        "first_frame":first,"through_first_frame":done.as_nanos()
                    }
                }),
                &site,
                "walk",
            );
        }
        Run::Route(frames) => frames,
    };
    let mut report = vec![];
    let mut detail = vec![];
    let mut raw = Vec::new();
    for lap in 0..2 {
        let mut samples = vec![];
        let mut uploaded = 0;
        let mut peak = 0;
        let mut peak_tick = 0;
        for n in 0..frames {
            let tick = n * site.scene.end() / (frames - 1);
            let ns = draw(tick)?;
            samples.push(ns);
            let stats = gpu.page_stats();
            let stream = &stats["stream"];
            let bytes = stream["read_bytes"].as_u64().unwrap();
            if ns > peak {
                peak = ns;
                peak_tick = tick;
            }
            if lap == 0 && (n == 0 || n == frames / 2 || n == frames - 1) {
                detail.push(json!({"tick":tick,"stream":stream}));
            }
            uploaded += bytes;
        }
        let slow = samples.iter().filter(|&&t| t > 1_000_000_000 / 30).count();
        raw.push(samples.clone());
        report.push(
            json!({"lap":lap+1,"frames":frames,"ns":crate::gpu::distribution(samples),
            "over_30hz":slow,"slowest_tick":peak_tick,"mesh_read_bytes":uploaded}),
        );
    }
    output(
        json!({"gpu":gpu.name(),"size":size,"setup_ms":ready,"first_frame_ns":first,
        "passes":report,"samples_ns":raw,"examples":detail,"end":gpu.page_stats(),
        "renderer":gpu.comparison()}),
        &site,
        "walk",
    )
}

use super::renderer::Recorder;
use crate::gpu::timing::{self, Request};

#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
pub(super) enum Inspection<'a> {
    Workload,
    Graph {
        warm: bool,
        omit: Option<timing::Omit>,
        png: Option<&'a Path>,
    },
}

#[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
pub(super) fn inspect(
    scene: cooked::Input,
    pack: &str,
    size: [u32; 2],
    tick: u32,
    camera: &str,
    mut backend: Selection,
    inspection: Inspection<'_>,
) -> Result<()> {
    ensure!(
        backend.native.is_some(),
        "Single-view diagnostics require --backend native"
    );
    ensure!(tick <= 1_000_000, "Tick out of range");
    let site = load(scene, pack, Some(&mut backend))?;
    let shot = site.view(camera, tick)?;
    let previous = tick.saturating_sub(1);
    let warmup = !matches!(inspection, Inspection::Graph { warm: false, .. });
    let initial = if warmup {
        site.view(camera, previous)?
    } else {
        shot
    };
    let gpu = Client::camera(&geometry(&site, backend, false, initial), size, false)?;
    #[cfg(fir_creek_standalone)]
    let Client::Native(device) = &gpu;
    #[cfg(not(fir_creek_standalone))]
    let Client::Native(device) = &gpu else {
        bail!("Expected a native renderer");
    };
    let before = if warmup {
        Some((
            animate(&site, previous, initial.focus()),
            initial.lens(gpu.aspect())?,
        ))
    } else {
        None
    };
    let prior = before
        .as_ref()
        .map(|(mesh, lens)| frame(mesh, *lens, previous));
    let moving = animate(&site, tick, shot.focus());
    let lens = shot.lens(gpu.aspect())?;
    let subject = frame(&moving, lens, tick);
    let mut report = json!({
        "version":1,"size":size,"tick":tick,"warmup_tick":warmup.then_some(previous),
        "lens":lens.record(),"renderer":gpu.comparison()
    });
    let mut valid = true;
    match inspection {
        Inspection::Workload => {
            report["command"] = json!("workload");
            report["indexed"] =
                device.workload(prior.as_ref().expect("workload always warms up"), &subject)?;
        }
        Inspection::Graph { omit, png, .. } => {
            let (graph, pixels) = device.graph(prior.as_ref(), &subject, omit)?;
            valid = graph["valid"] == true;
            report["command"] = json!("graph");
            report["omit"] = json!(omit);
            if let Some(pixels) = pixels {
                if let Some(path) = png {
                    capture::png_at(path, &pixels, size)?;
                }
                report["pixels_sha256"] = json!(capture::digest(&pixels));
            }
            report["graph"] = graph;
        }
    }
    report["end"] = gpu.page_stats();
    output(report, &site, camera)?;
    ensure!(
        valid,
        "Invalid command graph. See graph.error in the JSON report"
    );
    Ok(())
}

pub fn trace(
    scene: cooked::Input,
    pack: &str,
    size: [u32; 2],
    mode: &str,
    request: Request,
    camera: &str,
    mut backend: Selection,
) -> Result<()> {
    let path = match mode {
        "serial" => timing::Path::Serial,
        "queued" => timing::Path::Queued,
        _ => bail!("Choose serial or queued"),
    };
    let start = Instant::now();
    let site = load(scene, pack, Some(&mut backend))?;
    let initial = site.view(camera, 0)?;
    let loaded = Instant::now();
    let mut mesh = geometry(&site, backend, camera == "walk", initial);
    mesh.creek_timestamps = request.timestamps;
    let gpu = Client::camera(&mesh, size, true)?;
    let mut record = Recorder::new(&gpu, request, path);
    let opened = Instant::now();
    for n in 0..=request.frames {
        let at = Instant::now();
        let tick = n.saturating_sub(1) * site.scene.end() / (request.frames - 1);
        let shot = site.view(camera, tick)?;
        let lens = shot.lens(gpu.aspect())?;
        let moving = animate(&site, tick, shot.focus());
        record.draw(&gpu, &frame(&moving, lens, tick), tick, at, None)?;
    }
    let mut report = record.finish(&gpu)?;
    report["setup_ns"] = json!({
        "site":loaded.duration_since(start).as_nanos(),
        "renderer":opened.duration_since(loaded).as_nanos(),
        "before_warmup":opened.duration_since(start).as_nanos(),
    });
    output(report, &site, camera)
}

pub fn output(mut report: serde_json::Value, site: &Site, camera: &str) -> Result<()> {
    #[cfg(all(windows, target_arch = "x86_64", feature = "native-forest"))]
    {
        // Sample after the final drain while this renderer's device is alive.
        report["dxgi_after_drain"] = memory_sample(&report, taktvale_d3d12::node_zero_memory);
    }
    report["camera"] = json!(camera);
    report["scene"] = site.scene.summary()?;
    report["effects"] = crate::particles::get().summary();
    report["directory_sha256"] = json!(site.pack.digest);
    report["shader"] = json!(capture::digest(crate::gpu::woodland::SOURCE.as_bytes()));
    report["binary"] = json!(capture::digest(&fs::read(std::env::current_exe()?)?));
    report["look"] = crate::lighting::get().record();
    println!("{report}");
    Ok(())
}

#[cfg(any(test, all(windows, target_arch = "x86_64", feature = "native-forest")))]
fn memory_sample(
    report: &serde_json::Value,
    query: impl FnOnce(u32, u32, Option<&str>) -> Result<serde_json::Value>,
) -> serde_json::Value {
    use anyhow::Context;
    // A two-lap bench stores the adapter inside renderer. Traces also expose it at the root.
    let adapter = report
        .get("adapter")
        .filter(|a| a.is_object())
        .unwrap_or(&report["renderer"]["adapter"]);
    let number = |key: &str| -> Result<u32> {
        Ok(adapter[key]
            .as_u64()
            .context("Missing adapter ID")?
            .try_into()?)
    };
    let sample = || {
        query(
            number("vendor")?,
            number("device")?,
            adapter["luid"].as_str(),
        )
    };
    sample().unwrap_or_else(|e| json!({"status":"unavailable","reason":e.to_string()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_accepts_bench_and_trace_adapters() {
        let adapter = json!({"vendor":17,"device":23,"luid":"0000000000000123"});
        for report in [
            json!({"gpu":"test","renderer":{"adapter":adapter}}),
            json!({"adapter":adapter}),
        ] {
            assert_eq!(
                memory_sample(&report, |v, d, id| Ok(json!([v, d, id]))),
                json!([17, 23, "0000000000000123"])
            );
        }
        let report = json!({"renderer":{"adapter":{"vendor":1,"device":2}}});
        assert_eq!(
            memory_sample(&report, |v, d, id| Ok(json!([v, d, id]))),
            json!([1, 2, null])
        );
        let failed = memory_sample(&report, |_, _, _| bail!("No DXGI sample"));
        assert_eq!(
            failed,
            json!({"status":"unavailable","reason":"No DXGI sample"})
        );
    }

    #[test]
    fn optional_memory_cannot_discard_a_completed_run() {
        for report in [
            json!({"gpu":"unknown"}),
            json!({"adapter":{"vendor":1,"device":-1}}),
            json!({"renderer":{"adapter":{"vendor":1,"device":4294967296u64}}}),
        ] {
            let sample = memory_sample(&report, |_, _, _| panic!("unexpected query"));
            assert_eq!(sample["status"], "unavailable");
            assert!(!sample["reason"].as_str().unwrap().is_empty());
        }
    }
}
