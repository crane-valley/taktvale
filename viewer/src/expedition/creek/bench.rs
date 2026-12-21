use super::*;
use std::time::Instant;

pub fn measure(scene: Scene, pack: &str, size: [u32; 2], frames: u32) -> Result<()> {
    ensure!((16..=3600).contains(&frames), "Choose 16 to 3600 frames");
    let start = Instant::now();
    let site = load(scene, pack)?;
    let gpu = pollster::block_on(Gpu::camera(&geometry(&site), size))?;
    let target = gpu.benchmark_target();
    let ready = start.elapsed().as_millis();
    let draw = |tick: u32| -> Result<u64> {
        let at = Instant::now();
        let shot = site.view("walk", tick)?;
        let lens = shot.lens(gpu.aspect())?;
        let moving = animate(&site, tick, shot.focus());
        gpu.render_and_wait(&frame(&moving, lens, tick), &target)?;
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
    println!(
        "{}",
        json!({"gpu":gpu.info.name,"size":size,"setup_ms":ready,"first_frame_ns":first,
        "passes":report,"samples_ns":raw,"examples":detail,"end":gpu.page_stats(),
        "scene":site.scene.summary()?,"directory_sha256":site.pack.digest,
        "shader":capture::digest(crate::gpu::woodland::SOURCE.as_bytes()),
        "binary":capture::digest(&fs::read(std::env::current_exe()?)?),
        "look":crate::lighting::get().record()})
    );
    Ok(())
}

use crate::gpu::timing::{self, Recorder, Request};

pub fn trace(
    scene: Scene,
    pack: &str,
    size: [u32; 2],
    mode: &str,
    request: Request,
    camera: &str,
) -> Result<()> {
    let path = match mode {
        "serial" => timing::Path::Serial,
        "queued" => timing::Path::Queued,
        _ => bail!("Choose serial or queued"),
    };
    let site = load(scene, pack)?;
    site.view(camera, 0)?;
    let mut mesh = geometry(&site);
    mesh.creek_timestamps = request.timestamps;
    let gpu = pollster::block_on(Gpu::camera(&mesh, size))?;
    let target = gpu.benchmark_target();
    let mut record = Recorder::new(&gpu, request, path);
    for n in 0..=request.frames {
        let at = Instant::now();
        let tick = n.saturating_sub(1) * site.scene.end() / (request.frames - 1);
        let shot = site.view(camera, tick)?;
        let lens = shot.lens(gpu.aspect())?;
        let moving = animate(&site, tick, shot.focus());
        record.draw(
            &gpu,
            &frame(&moving, lens, tick),
            tick,
            at,
            Some(&target),
            None,
        )?;
    }
    output(record.finish(&gpu)?, &site, camera)
}

pub fn output(mut report: serde_json::Value, site: &Site, camera: &str) -> Result<()> {
    report["camera"] = json!(camera);
    report["scene"] = site.scene.summary()?;
    report["directory_sha256"] = json!(site.pack.digest);
    report["shader"] = json!(capture::digest(crate::gpu::woodland::SOURCE.as_bytes()));
    report["binary"] = json!(capture::digest(&fs::read(std::env::current_exe()?)?));
    report["look"] = crate::lighting::get().record();
    println!("{report}");
    Ok(())
}
