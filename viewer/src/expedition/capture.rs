use crate::{
    actors,
    director::{self, Anchors, Plan},
    gpu::{Frame, Gpu, H, Mode, W},
    hud::{self, Caption},
    math::{Camera, Lens, V, View, metres},
    play::Play,
    world::Stage,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::Path,
};
use taktvale_action::room3::Room;

const CAMERAS: [(&str, View); 3] = [
    ("fixed", View::Fixed),
    ("orbit", View::Orbit),
    ("free", View::Free),
];
const MODES: [(&str, Mode); 3] = [
    ("colour", Mode::Colour),
    ("depth", Mode::Depth),
    ("contact", Mode::Contact),
];

pub(crate) fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn png(path: &Path, data: &[u8]) -> Result<()> {
    png_at(path, data, [W, H])
}

pub fn png_at(path: &Path, data: &[u8], [width, height]: [u32; 2]) -> Result<()> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(data)?;
    writer.finish()?;
    Ok(())
}

pub(crate) fn read_pixels(path: &Path, hash: &Value, [width, height]: [u32; 2]) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= u64::from(width * height * 4) + 4_313_600,
        "Oversized capture"
    );
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info()?;
    let header = reader.info();
    ensure!(
        (header.width, header.height) == (width, height)
            && header.color_type == png::ColorType::Rgba
            && header.bit_depth == png::BitDepth::Eight
            && header.animation_control.is_none(),
        "Expected a single {width} x {height} RGBA frame"
    );
    let mut data = vec![0; (width * height * 4) as usize];
    let info = reader.next_frame(&mut data)?;
    ensure!(
        info.buffer_size() == data.len() && data.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
        "Incomplete or translucent capture"
    );
    ensure!(
        hash.as_str() == Some(&digest(&data)),
        "Mismatched pixel digest for {}",
        path.display()
    );
    Ok(data)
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

pub fn modes(plan: Option<&Plan>) -> &'static [(&'static str, Mode)] {
    if plan.is_some_and(|p| !p.diagnostics) {
        &MODES[..1]
    } else {
        &MODES
    }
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

pub fn manifest(path: &Path) -> Result<Value> {
    let mut bytes = vec![];
    File::open(path.join("capture.json"))?
        .take(262145)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 262144, "Manifest too large");
    let v: Value = serde_json::from_slice(&bytes)?;
    Plan::load(&v)?;
    ensure!(
        ["binary", "shader"].iter().all(|k| v[*k]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())))
            && ["name", "driver", "version", "backend"]
                .iter()
                .all(|k| v["adapter"][k].is_string()),
        "Missing capture provenance"
    );
    Ok(v)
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
    let stage = Stage::build(&room)?;
    ensure!(v["origin"] == json!(stage.origin), "Inconsistent origin");
    let plan = Plan::load(&v)?;
    let anchors = anchors(&stage, &play);
    let takes = director::takes(plan.as_ref(), &anchors, &CAMERAS, |view| {
        cameras(&room, &stage, &play, view)
    })?;
    director::verify(&v, &anchors, &takes)?;
    Ok(v)
}
pub fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|other| close(v, other)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| close(v, w))
        }
        (Value::Number(x), Value::Number(y)) => x
            .as_f64()
            .zip(y.as_f64())
            .is_some_and(|(s, t)| (s - t).abs() <= 1e-5),
        _ => false,
    }
}

pub(crate) fn errors(a: &[u8], b: &[u8], portable: bool) -> (bool, f64, f64) {
    let mut total = 0u64;
    let mut outliers = 0u64;
    for (left, right) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let mut worst = 0u8;
        for i in 0..3 {
            let error = left[i].abs_diff(right[i]);
            total += u64::from(error);
            worst = worst.max(error);
        }
        outliers += u64::from(worst > 24);
    }
    let count = (a.len() / 4) as f64;
    let mean = total as f64 / (3. * count);
    let fraction = outliers as f64 / count;
    let ok = if portable {
        mean <= 2. && fraction <= 0.02
    } else {
        total == 0
    };
    (ok, mean, fraction)
}

pub fn compare(a: &Path, b: &Path, portable: bool) -> Result<()> {
    let (left, right) = (load(a)?, load(b)?);
    ensure!(
        left["frame"] == right["frame"] && left["scene"] == right["scene"],
        "Different scene, tick or logical state"
    );
    compare_frames(a, b, &left, &right, portable, &CAMERAS)
}

pub fn compare_frames(
    a: &Path,
    b: &Path,
    left: &Value,
    right: &Value,
    portable: bool,
    cameras: &[(&str, View)],
) -> Result<()> {
    ensure!(
        close(&left["cameras"], &right["cameras"]),
        "Different cameras"
    );
    ensure!(
        left["version"] == right["version"]
            && left["director"] == right["director"]
            && left["size"] == right["size"]
            && left["shader"] == right["shader"]
            && left["presentation"] == right["presentation"]
            && left["water"] == right["water"]
            && left["geometry"] == right["geometry"]
            && left["characters"] == right["characters"],
        "Incompatible presentation options"
    );
    if !portable {
        ensure!(
            left["binary"] == right["binary"] && left["adapter"] == right["adapter"],
            "Strict repeat requires the same binary and adapter"
        );
    }
    let mut ok = true;
    let mut results = json!({});
    let plan = Plan::load(left)?;
    let size = plan.as_ref().map_or([W, H], Plan::size);
    let labels = if let Some(p) = &plan {
        p.labels()
    } else {
        cameras.iter().map(|&(k, _)| k.to_owned()).collect()
    };
    let modes = modes(plan.as_ref());
    let count = labels.len() * modes.len();
    for report in [left, right] {
        ensure!(
            report["images"]
                .as_object()
                .is_some_and(|obj| obj.len() == count),
            "Unexpected image count"
        );
    }
    for label in labels {
        for &(mode, _) in modes {
            let name = format!("{label}-{mode}.png");
            let x = read_pixels(&a.join(&name), &left["images"][&name], size)?;
            let y = read_pixels(&b.join(&name), &right["images"][&name], size)?;
            let (pass, mean, fraction) = errors(&x, &y, portable);
            results[&name] = json!({"mean":mean,"fraction":fraction,"pass":pass});
            ok &= pass;
        }
    }
    println!(
        "{}",
        json!({"version":1,"portable":portable,"pass":ok,"images":results})
    );
    ensure!(ok, "Capture error exceeded tolerance");
    Ok(())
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
