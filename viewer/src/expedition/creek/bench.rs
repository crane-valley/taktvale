use super::*;
use std::time::Instant;

pub fn measure(
    scene: Scene,
    pack: &str,
    size: [u32; 2],
    frames: u32,
    backend: Selection,
) -> Result<()> {
    ensure!((16..=3600).contains(&frames), "Choose 16 to 3600 frames");
    let start = Instant::now();
    let site = load(scene, pack)?;
    let gpu = Client::camera(&geometry(&site, backend), size, true)?;
    let ready = start.elapsed().as_millis();
    let draw = |tick: u32| -> Result<u64> {
        let at = Instant::now();
        let shot = site.view("walk", tick)?;
        let lens = shot.lens(gpu.aspect())?;
        let moving = animate(&site, tick, shot.focus());
        gpu.render_and_wait(&frame(&moving, lens, tick))?;
        Ok(at.elapsed().as_nanos() as u64)
    };
    let first = draw(0)?;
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

pub fn trace(
    scene: Scene,
    pack: &str,
    size: [u32; 2],
    mode: &str,
    request: Request,
    camera: &str,
    backend: Selection,
) -> Result<()> {
    let path = match mode {
        "serial" => timing::Path::Serial,
        "queued" => timing::Path::Queued,
        _ => bail!("Choose serial or queued"),
    };
    let start = Instant::now();
    let site = load(scene, pack)?;
    site.view(camera, 0)?;
    let loaded = Instant::now();
    let mut mesh = geometry(&site, backend);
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
        use anyhow::Context;
        // Sample after the final drain while this renderer's device is alive.
        let adapter = &report["adapter"];
        let number = |key: &str| -> Result<u32> {
            Ok(adapter[key]
                .as_u64()
                .context("Missing adapter ID")?
                .try_into()?)
        };
        report["dxgi_after_drain"] = taktvale_d3d12::node_zero_memory(
            number("vendor")?,
            number("device")?,
            adapter["luid"].as_str(),
        )
        .unwrap_or_else(|e| json!({"status":"unavailable","reason":e.to_string()}));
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
