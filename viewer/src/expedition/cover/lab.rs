use super::*;
use crate::{
    gpu::{Frame, Gpu, H, Mode, W},
    lighting,
    math::{Lens, Y},
    mesh::Mesh,
    wilds::land::{self, Chart, Trail},
};
use anyhow::anyhow;
use std::{fs, io::Write};
use taktvale_action::frontier::{Mission, SAMPLE, units};

pub(super) fn study(dir: &Path, orbit: Option<(&str, u32)>) -> Result<()> {
    let views = [
        (
            "meadow",
            [24, 10],
            V(-1.95, 0.96, 1.64),
            V(0., 0.35, 0.),
            2.43,
        ),
        (
            "boulder",
            [21, 15],
            V(-3.54, 2.24, 2.78),
            V(0.18, 0.97, 0.),
            2.49,
        ),
        (
            "bank",
            [31, 8],
            V(-2.34, 1.04, 2.87),
            V(-0.22, 0.29, 0.),
            2.41,
        ),
        (
            "trail",
            [19, 13],
            V(4.75, 3.91, 5.62),
            V(0., 0.68, 0.),
            2.44,
        ),
        (
            "summit",
            [54, 16],
            V(-2.79, 2.49, -3.48),
            V(0., 0.97, -0.07),
            3.08,
        ),
    ];
    if let Some((name, count)) = orbit {
        ensure!((2..=360).contains(&count), "Choose 2 to 360 frames");
        ensure!(
            views.iter().any(|v| v.0 == name),
            "Choose meadow, boulder, bank, trail or summit"
        );
    }
    ensure!(!dir.try_exists()?, "Use a fresh cover study directory");
    let m = Mission::read(SAMPLE.as_bytes()).map_err(|e| anyhow!(e))?;
    let chart = Chart::expedition(units(m.spawn[0]), &m.land);
    let mut trail = Trail::new(chart, lighting::get().lean);
    let gpu = pollster::block_on(Gpu::new(None, &land::horizon()))?;
    fs::create_dir(dir)?;
    let mut images = vec![];
    for (name, cell, delta, target, focal) in views {
        if orbit.is_some_and(|(view, _)| view != name) {
            continue;
        }
        let at = chart.cell(cell);
        let mut moving = Mesh::default();
        trail.place(at, &mut moving)?;
        for i in 0..orbit.map_or(1, |(_, n)| n) {
            let (offset, tick, file) = if let Some((_, count)) = orbit {
                let u = i as f32 / (count - 1) as f32;
                let pan = (u * u * (3. - 2. * u) - 0.5) * 1.04;
                let v = target + (delta - target).offset(pan);
                (v, 120 + i * 2, format!("frame-{i:04}.png"))
            } else {
                (delta, 120, format!("{name}.png"))
            };
            let forward = (target - offset).unit();
            let right = forward.cross(Y).unit();
            let lens = Lens {
                eye: at + offset,
                forward,
                right,
                up: right.cross(forward),
                aspect: W as f32 / H as f32,
                focal,
            };
            let image = gpu.pixels(&Frame {
                lens,
                mode: Mode::Colour,
                seconds: tick as f32 / 60.,
                focus: at,
                moving: &moving,
                overlay: &[],
            })?;
            capture::png(&dir.join(&file), &image)?;
            images.push(json!({"view":name,"file":file,"tick":tick,"cell":cell,"lens":lens.record(),"pixels":capture::digest(&image),
            "cover":gpu.page_stats()["vegetation"]["cover"]}));
        }
    }
    let record = json!({"version":1,"frames_per_second":30,"adapter":gpu.info.name,"size":[W,H],"presentation":lighting::get().record(),"images":images});
    if let Some(asset) = boulder::get() {
        File::create_new(dir.join("boulder.obj"))?.write_all(&asset.bytes)?;
    }
    File::create_new(dir.join("trees.json"))?
        .write_all(crate::forest::trees::get().text().as_bytes())?;
    File::create_new(dir.join("cover.json"))?.write_all(get().text().as_bytes())?;
    File::create_new(dir.join("study.json"))?.write_all(&serde_json::to_vec_pretty(&record)?)?;
    println!(
        "{}",
        json!({"adapter":gpu.info.name,"frames":images.len(),"statistics":gpu.page_stats()["vegetation"]["cover"]})
    );
    Ok(())
}
