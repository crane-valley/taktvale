use super::*;
use crate::{
    capture::{self, png},
    gpu::{H, W},
};
use anyhow::Context;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write};

const CAMERAS: [(&str, View); 2] = [("orbit", View::Orbit), ("fixed", View::Fixed)];

fn sample(battle: &mut Battle, tick: u32) -> Result<serde_json::Value> {
    let len = battle
        .tape
        .as_ref()
        .map_or(battle.timeline.hunt().script().ticks, Timeline::boundary);
    ensure!(tick < len, "Tick outside encounter");
    for _ in 0..tick {
        battle.step()?
    }
    let before = *battle.timeline.hunt().state();
    let orders = if let Some(ref tape) = battle.tape {
        tape.orders(tick)?
    } else {
        battle.timeline.hunt().scripted()
    };
    battle.step()?;
    battle.paused = true;
    let state = *battle.timeline.hunt().state();
    Ok(
        json!({"version":1,"size":[W,H],"slot":battle.slot,"tick":tick,"encounter":battle.timeline.hunt().script().digest(),
        "trace":battle.timeline.digest(),"before":before,"orders":orders,"after":state,"events":battle.timeline.last()}),
    )
}

pub fn save(mut battle: Battle, tick: u32, path: &Path) -> Result<()> {
    let mut manifest = sample(&mut battle, tick)?;
    let state = *battle.timeline.hunt().state();
    let gpu = pollster::block_on(Gpu::new(None, &battle.scenery))?;
    fs::create_dir(path).context("Choose a new capture directory")?;
    manifest["characters"] = crate::rig::identity();
    manifest["presentation"] = crate::lighting::get().record();
    manifest["adapter"] = json!({"name":gpu.info.name,"driver":gpu.info.driver,"version":gpu.info.driver_info,"backend":format!("{:?}",gpu.info.backend)});
    manifest["binary"] = json!(format!(
        "{:x}",
        Sha256::digest(fs::read(std::env::current_exe()?)?)
    ));
    manifest["shader"] = json!(format!(
        "{:x}",
        Sha256::digest(crate::gpu::SOURCE.as_bytes())
    ));
    for (label, view) in CAMERAS {
        battle.camera.view = view;
        let aspect = W as f32 / H as f32;
        manifest["cameras"][label] = battle.lens(aspect).record();
        for (name, mode) in [
            ("colour", Mode::Colour),
            ("contact", Mode::Contact),
            ("depth", Mode::Depth),
        ] {
            let bytes = battle.render(mode, aspect, |frame| gpu.pixels(&frame))?;
            if let Some(view) = gpu.stream_view().as_object() {
                manifest["geometry"][label] = json!(view);
            }
            let file = format!("{label}-{name}.png");
            png(&path.join(&file), &bytes)?;
            manifest["images"][file] = json!(format!("{:x}", Sha256::digest(bytes)));
        }
    }
    ensure!(
        state == *battle.timeline.hunt().state(),
        "Display changed the combat state"
    );
    battle.timeline.save(&path.join("prefix.tvh"))?;
    let mut f = File::create_new(path.join("capture.json"))?;
    writeln!(f, "{manifest}")?;
    println!(
        "{}",
        json!({"tick":tick,"trace":battle.timeline.digest(),"strikes":battle.timeline.last().strikes})
    );
    Ok(())
}

fn check(path: &Path) -> Result<serde_json::Value> {
    let v = capture::manifest(path)?;
    let tape = Timeline::load(&path.join("prefix.tvh"))?;
    let tick = tape
        .boundary()
        .checked_sub(1)
        .context("Empty capture history")?;
    let mut game = Battle::new(tape.hunt().script().clone())?;
    let slot = v["slot"].as_u64().context("Missing selected seat")?;
    ensure!(slot < 4, "Invalid seat");
    game.slot = slot as usize;
    game.tape = Some(tape);
    game.demo = true;
    game.face_enemy();
    let expected = sample(&mut game, tick)?;
    for (key, value) in expected.as_object().unwrap() {
        ensure!(
            v.get(key) == Some(value),
            "Capture disagrees with replay at {key}"
        );
    }
    for (label, view) in CAMERAS {
        game.camera.view = view;
        ensure!(
            capture::close(
                &game.lens(W as f32 / H as f32).record(),
                &v["cameras"][label]
            ),
            "Inconsistent {label} camera"
        );
    }
    Ok(v)
}

pub fn compare(a: &Path, b: &Path, portable: bool) -> Result<()> {
    let (left, right) = (check(a)?, check(b)?);
    ensure!(
        left["slot"] == right["slot"]
            && left["trace"] == right["trace"]
            && left["encounter"] == right["encounter"],
        "Different turn history or seat"
    );
    capture::compare_frames(a, b, &left, &right, portable, &CAMERAS)
}
