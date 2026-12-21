use crate::{
    actors,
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

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn png(path: &Path, data: &[u8]) -> Result<()> {
    let mut encoder = png::Encoder::new(File::create_new(path)?, W, H);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(data)?;
    writer.finish()?;
    Ok(())
}

fn read_pixels(path: &Path, hash: &Value) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    ensure!(file.metadata()?.len() <= 8_000_000, "Oversized capture");
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info()?;
    let header = reader.info();
    ensure!(
        (header.width, header.height) == (W, H)
            && header.color_type == png::ColorType::Rgba
            && header.bit_depth == png::BitDepth::Eight
            && header.animation_control.is_none(),
        "Expected a single 1280 x 720 RGBA frame"
    );
    let mut data = vec![0; (W * H * 4) as usize];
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

pub fn capture(room: &Room, tick: u32, path: &Path) -> Result<()> {
    let play = Play::sample(room, tick)?;
    let stage = Stage::build(room)?;
    let gpu = pollster::block_on(Gpu::new(None, &stage.geometry))?;
    let info = &gpu.info;
    fs::create_dir(path).context("Capture destination must be a new directory")?;
    let mut manifest = json!({
        "version":1,"presentation":crate::lighting::get().record(),"layout":room.layout_id(),"scene":room.scene(),"frame":play.record(),
        "cameras":{},"images":{},"size":[W,H],"origin":stage.origin,
        "binary":digest(&fs::read(std::env::current_exe()?)?),
        "shader":digest(crate::gpu::SOURCE.as_bytes()),
        "characters":crate::rig::identity(),
        "adapter":{"name":info.name,"driver":info.driver,"version":info.driver_info,"backend":format!("{:?}",info.backend)},
    });
    for (label, view) in CAMERAS {
        let lens = cameras(room, &stage, &play, view);
        manifest["cameras"][label] = lens.record();
        for (mode_name, mode) in MODES {
            let name = format!("{label}-{mode_name}.png");
            let moving = actors::actors(room, &stage, &play, mode);
            let ui = hud::draw(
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
            );
            let pixels = gpu.pixels(&Frame {
                lens,
                focus: stage.focus,
                seconds: play.state().tick as f32 / 60.,
                mode,
                moving: &moving,
                overlay: &ui.0,
            })?;
            png(&path.join(&name), &pixels)?;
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
        json!({"version":1,"tick":tick,"layout":room.layout_id(),"adapter":manifest["adapter"],"images":manifest["images"]})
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
    ensure!(
        v["version"] == 1 && v["size"] == json!([W, H]),
        "Invalid capture version or dimensions"
    );
    ensure!(
        v["binary"]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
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
    for (label, view) in CAMERAS {
        let expected = cameras(&room, &stage, &play, view).record();
        ensure!(
            close(&expected, &v["cameras"][label]),
            "Invalid camera: {label}"
        );
    }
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

fn errors(a: &[u8], b: &[u8], portable: bool) -> (bool, f64, f64) {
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
        left["presentation"] == right["presentation"]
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
    for (label, _) in cameras {
        for (mode, _) in MODES {
            let name = format!("{label}-{mode}.png");
            let x = read_pixels(&a.join(&name), &left["images"][&name])?;
            let y = read_pixels(&b.join(&name), &right["images"][&name])?;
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
