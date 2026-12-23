use crate::{
    actors,
    director::{self, Anchors, Plan},
    gpu::{Frame, Gpu, H, W},
    hud::{self, Caption},
    math::{Camera, Lens, V, View, metres},
    play::Play,
    world::Stage,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
mod placement;
mod shared;
pub use placement::compare_translated;
pub(crate) use shared::{close, digest, errors, png_at, read_pixels};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use taktvale_action::room3::Room;

const CAMERAS: [(&str, View); 3] = [
    ("fixed", View::Fixed),
    ("orbit", View::Orbit),
    ("free", View::Free),
];
mod album;
pub use album::{compare_frames, manifest, modes};
use album::{finish, measure};

pub fn png(path: &Path, data: &[u8]) -> Result<()> {
    png_at(path, data, [W, H])
}

fn cameras(room: &Room, stage: &Stage, play: &Play, view: View) -> Lens {
    let feet = metres(play.state().body.feet().world(), stage.origin);
    let mut camera = Camera::new(view);
    if view == View::Free {
        camera.azimuth = -0.83;
        camera.pitch = 0.52;
        let away = V(0., camera.pitch.sin(), camera.pitch.cos()).offset(camera.azimuth);
        camera.eye = feet + V(0., 0.92, 0.) + away * 5.;
    }
    camera.lens(feet, stage.focus, W as f32 / H as f32).avoid(
        camera,
        feet,
        stage.origin,
        room.space().solids(),
    )
}

fn anchors(stage: &Stage, play: &Play) -> Anchors {
    Anchors::from([
        ("origin".into(), V::default()),
        ("focus".into(), stage.focus),
        (
            "traveller".into(),
            metres(play.state().body.feet().world(), stage.origin),
        ),
    ])
}

pub fn save(room: &Room, tick: u32, path: &Path, plan: Option<Plan>) -> Result<()> {
    let play = Play::sample(room, tick)?;
    let stage = Stage::build(room)?;
    let plan = plan.as_ref();
    let anchors = anchors(&stage, &play);
    let takes = director::takes(plan, &anchors, &CAMERAS, |view| {
        cameras(room, &stage, &play, view)
    })?;
    let size = plan.map_or([W, H], Plan::size);
    let gpu = pollster::block_on(Gpu::camera(&stage.geometry, size))?;
    let info = &gpu.info;
    fs::create_dir(path).context("Capture destination must be a new directory")?;
    let mut manifest = json!({
        "version":1,"presentation":crate::lighting::get().record(),"water":gpu.water_view(),"layout":room.layout_id(),"scene":room.scene(),"frame":play.record(),
        "cameras":{},"images":{},"size":[W,H],"origin":stage.origin,
        "binary":digest(&fs::read(std::env::current_exe()?)?),
        "shader":digest(crate::gpu::SOURCE.as_bytes()),
        "characters":crate::rig::identity(),
        "adapter":{"name":info.name,"driver":info.driver,"version":info.driver_info,"backend":format!("{:?}",info.backend)},
    });
    if let Some(art) = stage.translated_art() {
        manifest["translated_art"] = json!(art);
    }
    if let Some(p) = plan {
        p.attach(&mut manifest, &anchors);
    }
    for take in takes {
        let lens = take.lens;
        let label = &take.label;
        manifest["cameras"][label] = lens.record();
        for &(mode_name, mode) in modes(plan) {
            let name = format!("{label}-{mode_name}.png");
            let moving = actors::actors(room, &stage, &play, mode);
            let ui = if let Some(view) = take.view {
                hud::draw(
                    &stage,
                    room,
                    &play,
                    lens,
                    Caption {
                        view,
                        mode,
                        paused: true,
                        route: true,
                        help: false,
                        recording: None,
                    },
                )
            } else {
                hud::Hud::default()
            };
            let pixels = gpu.pixels(&Frame {
                lens,
                focus: stage.focus,
                seconds: play.state().tick as f32 / 60.,
                mode,
                moving: &moving,
                overlay: &ui.0,
            })?;
            png_at(&path.join(&name), &pixels, size)?;
            manifest["images"][&name] = json!(digest(&pixels));
            if let Some(view) = gpu.stream_view().as_object() {
                manifest["geometry"][label] = json!(view);
            }
        }
    }
    ensure!(
        play.record() == manifest["frame"],
        "Rendering changed logical state"
    );
    let mut file = File::create_new(path.join("capture.json"))?;
    writeln!(file, "{manifest}")?;
    println!(
        "{}",
        json!({"version":manifest["version"],"tick":tick,"layout":room.layout_id(),"adapter":manifest["adapter"],"images":manifest["images"]})
    );
    Ok(())
}

fn load(path: &Path) -> Result<Value> {
    let v = manifest(path)?;
    let room = Room::read(&serde_json::to_vec(&v["scene"])?)?;
    let tick = u32::try_from(v["frame"]["tick"].as_u64().context("Missing tick")?)?;
    let play = Play::sample(&room, tick)?;
    ensure!(
        v["layout"] == room.layout_id() && v["frame"] == play.record(),
        "Capture disagrees with replay"
    );
    let art = v.get("translated_art");
    let stage = Stage::resolve(&room, art.is_some())?;
    ensure!(
        art == stage.translated_art().map(Value::from).as_ref(),
        "Inconsistent translated artwork"
    );
    ensure!(v["origin"] == json!(stage.origin), "Inconsistent origin");
    let plan = Plan::load(&v)?;
    let anchors = anchors(&stage, &play);
    let takes = director::takes(plan.as_ref(), &anchors, &CAMERAS, |view| {
        cameras(&room, &stage, &play, view)
    })?;
    director::verify(&v, &anchors, &takes)?;
    Ok(v)
}
pub fn compare(a: &Path, b: &Path, portable: bool) -> Result<()> {
    let (left, right) = (load(a)?, load(b)?);
    ensure!(
        left["frame"] == right["frame"] && left["scene"] == right["scene"],
        "Different scene, tick or logical state"
    );
    compare_frames(a, b, &left, &right, portable, &CAMERAS)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_and_portable_tolerances_reject_deliberate_changes() {
        let a = vec![255; 400];
        let mut b = a.clone();
        assert!(errors(&a, &b, false).0);
        b[0] = 0;
        assert!(!errors(&a, &b, false).0);
        assert!(errors(&a, &b, true).0);
        b[4] = 0;
        b[8] = 0;
        assert!(!errors(&a, &b, true).0);
        b.fill(250);
        assert!(!errors(&a, &b, true).0);
        assert!(!close(&json!({"eye":[0,1,2]}), &json!({"eye":[0,1,3]})));
    }
}
