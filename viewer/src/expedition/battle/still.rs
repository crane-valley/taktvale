use super::*;
use crate::{
    capture,
    director::{self, Anchors, Plan},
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

fn anchors(battle: &Battle, plan: Option<&Plan>) -> Anchors {
    let hunt = battle.timeline.hunt();
    let state = hunt.state();
    let zones = hunt.zones(state.boss, battle.display_tick());
    let mut values = Anchors::from([
        ("origin".into(), V::default()),
        ("boss".into(), battle.centre()),
        ("crown".into(), units(zones.crown.at)),
        ("shell".into(), units(zones.shell.at)),
    ]);
    for (i, p) in state.members.iter().enumerate() {
        values.insert(format!("p{}", i + 1), units(p.body.feet().world()));
    }
    if let Some(plan) = plan {
        let impacts = battle
            .effects
            .iter()
            .filter(|fx| fx.tick == battle.display_tick())
            .map(|fx| fx.contact.point);
        let extra = cues::anchors(&battle.timeline, impacts);
        values.extend(extra.into_iter().filter(|(name, _)| plan.uses(name)));
    }
    values
}

fn takes(
    battle: &mut Battle,
    plan: Option<&Plan>,
    anchors: &Anchors,
) -> Result<Vec<director::Take>> {
    director::takes(plan, anchors, &CAMERAS, |view| {
        battle.camera.view = view;
        battle.lens(W as f32 / H as f32)
    })
}

pub fn save(mut battle: Battle, tick: u32, path: &Path, plan: Option<Plan>) -> Result<()> {
    let mut manifest = sample(&mut battle, tick)?;
    let state = *battle.timeline.hunt().state();
    let plan = plan.as_ref();
    let anchors = anchors(&battle, plan);
    let takes = takes(&mut battle, plan, &anchors)?;
    let size = plan.map_or([W, H], Plan::size);
    let gpu = pollster::block_on(Gpu::camera(&battle.scenery, size))?;
    fs::create_dir(path).context("Choose a new capture directory")?;
    manifest["characters"] = crate::rig::identity();
    manifest["presentation"] = crate::lighting::get().record();
    manifest["water"] = gpu.water_view();
    manifest["adapter"] = json!({"name":gpu.info.name,"driver":gpu.info.driver,"version":gpu.info.driver_info,"backend":format!("{:?}",gpu.info.backend)});
    manifest["binary"] = json!(format!(
        "{:x}",
        Sha256::digest(fs::read(std::env::current_exe()?)?)
    ));
    manifest["shader"] = json!(format!(
        "{:x}",
        Sha256::digest(crate::gpu::SOURCE.as_bytes())
    ));
    if let Some(p) = plan {
        p.attach(&mut manifest, &anchors);
    }
    for take in takes {
        let label = &take.label;
        manifest["cameras"][label] = take.lens.record();
        for &(name, mode) in capture::modes(plan) {
            let bytes = if let Some(p) = plan {
                let moving = battle.compose(mode, p.markers);
                gpu.pixels(&Frame {
                    lens: take.lens,
                    focus: V::default(),
                    seconds: battle.timeline.boundary() as f32 / 60.,
                    mode,
                    moving: &moving,
                    overlay: &[],
                })?
            } else {
                battle.camera.view = take.view.unwrap();
                battle.render(mode, take.lens.aspect, |frame| gpu.pixels(&frame))?
            };
            if let Some(view) = gpu.stream_view().as_object() {
                manifest["geometry"][label] = json!(view);
            }
            let file = format!("{label}-{name}.png");
            capture::png_at(&path.join(&file), &bytes, size)?;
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
    let plan = Plan::load(&v)?;
    let mut expected = sample(&mut game, tick)?;
    if let Some(p) = &plan {
        expected["version"] = json!(2);
        expected["size"] = json!(p.size());
    }
    for (key, value) in expected.as_object().unwrap() {
        ensure!(
            v.get(key) == Some(value),
            "Capture disagrees with replay at {key}"
        );
    }
    let anchors = anchors(&game, plan.as_ref());
    let views = takes(&mut game, plan.as_ref(), &anchors)?;
    director::verify(&v, &anchors, &views)?;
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
