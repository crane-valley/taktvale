//! Compare the local cameras in isolation with interleaved world snapshots.
use super::{
    Frame, Plan,
    evidence::{Comparison, Image, dimensions, page},
};
use crate::{
    capture,
    creek::{Client, Selection, Site, animate, frame, geometry, load, report::save, scene::Shot},
    gpu::woodland,
    look,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc, time::Instant};

struct Survey<'a> {
    site: Arc<Site>,
    size: [u32; 2],
    backend: Selection,
    dir: &'a Path,
}

impl Survey<'_> {
    fn open(&self, first: Shot) -> Result<Client> {
        let mesh = geometry(&self.site, self.backend.clone(), true, first);
        Client::camera(&mesh, self.size, false)
    }

    fn record(&self, gpu: &Client, step: &Frame, shot: Shot, file: String) -> Result<Image> {
        if step.cut {
            gpu.reset_history();
        }
        let lens = shot.lens(gpu.aspect())?;
        let motion = animate(&self.site, step.tick, shot.focus());
        let start = Instant::now();
        let rgba = gpu.pixels(&frame(&motion, lens, step.tick))?;
        let elapsed = start.elapsed();
        let stats = gpu.page_stats();
        let previous_camera_accepted = stats["direct"]["previous_camera_accepted"]
            .as_bool()
            .context("Missing temporal camera decision")?;
        let path = self.dir.join(&file);
        let pixels = capture::digest(&rgba);
        capture::png_at(&path, &rgba, self.size)?;
        Ok(Image {
            file,
            pixels,
            draw_and_readback_us: elapsed.as_micros() as u64,
            previous_camera_accepted,
            wind: stats["wind"].clone(),
            particles: stats["particles"].clone(),
            allocations: json!({
                "texture_bytes":stats["texture_bytes"],
                "history_bytes":stats["direct"]["history_bytes"],
                "bounce_maps_bytes":stats["bounce_maps_bytes"],
                "mesh":stats["direct"],
            }),
        })
    }

    fn isolated(&self, lane: usize, steps: &[Frame]) -> Result<(Value, Vec<Image>)> {
        let gpu = self.open(steps[0].reference)?;
        let images = steps
            .iter()
            .enumerate()
            .map(|(i, s)| self.record(&gpu, s, s.reference, format!("local-{lane}-{i:02}.png")))
            .collect::<Result<_>>()?;
        Ok((gpu.comparison(), images))
    }
}

pub(in crate::creek) fn capture_pair(
    input: crate::creek::cooked::Input,
    pack: &str,
    plan_file: &Path,
    dir: &Path,
    size: [u32; 2],
    mut backend: Selection,
) -> Result<()> {
    ensure!(
        backend.temporal != Some(false),
        "Paired captures require wind history"
    );
    backend.temporal = Some(true);
    dimensions(size)?;
    let plan = Plan::read(plan_file)?;
    let frames = plan.resolve(&input.scene)?;
    ensure!(!dir.try_exists()?, "Choose a new capture directory");
    let test = Survey {
        site: load(input, pack, Some(&mut backend))?,
        size,
        backend,
        dir,
    };
    let site = &test.site;
    fs::create_dir(dir)?;
    save(&dir.join("scene.json"), &site.scene.text()?)?;
    save(
        &dir.join("plan.json"),
        &serde_json::to_string_pretty(&plan)?,
    )?;
    let look = look::save(dir, false, false)?;

    // Neither control client survives into the paired run. The paired
    // clients share the source, but own their targets, streams and history.
    let (renderer, a) = test.isolated(0, &frames[0])?;
    let (other, b) = test.isolated(1, &frames[1])?;
    let reference = [a, b];
    let clients = [
        test.open(frames[0][0].resolved)?,
        test.open(frames[1][0].resolved)?,
    ];
    ensure!(
        renderer == other && clients.iter().all(|g| g.comparison() == renderer),
        "Renderer or adapter changed during capture"
    );
    let mut rows = vec![];
    let comparison = Comparison {
        dir,
        size,
        frames: &frames,
    };
    for i in 0..frames[0].len() {
        for lane in [i % 2, 1 - i % 2] {
            let step = &frames[lane][i];
            let observed = test.record(
                &clients[lane],
                step,
                step.resolved,
                format!("world-{lane}-{i:02}.png"),
            )?;
            rows.push(comparison.row(lane, i, &reference[lane][i], &observed)?);
        }
    }
    let summary = comparison.summary(&rows);
    let matched = summary["ok"] == true;
    let report = json!({
        "summary":summary,"scene_sha256":site.scene.digest()?,"directory_sha256":site.pack.digest,
        "plan":plan,"look":look,"exposure":site.scene.sky.exposure,"renderer":renderer,
        "shader":capture::digest(woodland::SOURCE.as_bytes()),
        "binary":capture::digest(&fs::read(std::env::current_exe()?)?),
        "frames":rows
    });
    let encoded = serde_json::to_string(&report)?;
    save(&dir.join("index.html"), &page(&encoded))?;
    save(&dir.join("views.json"), &encoded)?;
    println!("{summary}");
    ensure!(matched, "Paired view check failed. Inspect views.json");
    Ok(())
}
