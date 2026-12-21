use super::*;
use crate::{
    actors::{Walker, traveller},
    capture,
    frontier::field::banner,
    gpu::{Frame, Gpu, H, Mode, W},
    lighting,
    math::{Lens, Z},
    mesh::Mesh,
    wilds::land::{self, Chart, Trail},
};
use anyhow::anyhow;
use serde_json::json;
use std::{fs, io::Write, path::Path};
use taktvale_action::frontier::{Mission, SAMPLE, units};

pub(super) fn study(dir: &Path, count: u32) -> Result<()> {
    ensure!(!dir.try_exists()?, "Use a fresh wind study directory");
    let m = Mission::read(SAMPLE.as_bytes()).map_err(|e| anyhow!(e))?;
    let chart = Chart::expedition(units(m.spawn[0]), &m.land);
    let at = chart.cell([33, 9]);
    let mut moving = Mesh::default();
    traveller(
        &mut moving,
        &Walker {
            feet: at,
            yaw: 0.32,
            stride: 0.,
            time: 0.19,
            lower: 0.,
            air: false,
            cloak: 0xe94526,
            swing: 0.,
            blade_tip: None,
        },
    );
    let pole = at + X * 1.22 + Z * 0.73;
    banner(
        &mut moving,
        V(pole.0, chart.ground(pole.0, pole.2), pole.2),
        X,
        0.65,
    );
    Trail::new(chart, lighting::get().lean).place(at, &mut moving)?;
    let gpu = pollster::block_on(Gpu::new(None, &land::horizon()))?;
    fs::create_dir(dir)?;
    let mut images = vec![];
    let mut shot = |id: usize, tick: u32, file: String| -> Result<()> {
        let (delta, point, focal) = [
            (V(-0.82, 0.99, -4.86), V(0.41, 1.246, 0.), 3.05),
            (V(-0.61, 1.54, -1.84), Y * 1.54, 3.81),
            (V(-1.62, 1.35, 3.19), V(-0.17, 1.05, 0.), 3.00),
        ][id];
        let eye = at + delta;
        let forward = (point - delta).unit();
        let right = forward.cross(Y).unit();
        let lens = Lens {
            eye,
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
        images.push(json!({"file":file,"tick":tick,"pixels":capture::digest(&image),"lens":lens.record(),"wind":gpu.page_stats()["wind"]}));
        Ok(())
    };
    if count == 0 {
        for (id, name) in ["hero", "hair", "mantle"].into_iter().enumerate() {
            for t in [12, 87] {
                shot(id, t, format!("{name}-{t}.png"))?;
            }
        }
    } else {
        for i in 0..count {
            shot(0, i * 2, format!("frame-{i:04}.png"))?;
        }
    }
    let record = json!({"version":1,"adapter":gpu.info.name,"size":[W,H],"frames_per_second":30,"presentation":lighting::get().record(),"images":images});
    let mut manifest = File::create_new(dir.join("study.json"))?;
    manifest.write_all(&serde_json::to_vec_pretty(&record)?)?;
    manifest.sync_all()?;
    println!(
        "{}",
        json!({"adapter":gpu.info.name,"frames":images.len(),"wind":gpu.page_stats()["wind"]})
    );
    Ok(())
}
