use super::*;
use taktvale_action::frontier::compose;

const SCENE: &[u8] = include_bytes!("../../examples/knockdown/scene.json");

#[test]
fn seeking_and_render_cadence_rebuild_the_same_fall() -> Result<()> {
    let b: compose::Brief =
        serde_json::from_slice(include_bytes!("../../examples/knockdown/brief.json"))?;
    let save = compose::compose(b.mission, &b.sheet)
        .map_err(|v| anyhow::anyhow!("{:?}", v))?
        .save;
    let mut game = Session {
        take: Take::index(save)?,
        scene: Scene::read(SCENE)?,
        weather: Weather::default(),
        book: Book::new()?,
    };
    let (t, camera) = game.camera("landing")?;
    assert_eq!(t, 1052);
    let plan = clip::Plan::compile(
        &game.take,
        &game.scene,
        game.weather,
        include_bytes!("../../examples/knockdown/fall.json"),
    )?;
    let mantle = clip::Plan::compile(
        &game.take,
        &game.scene,
        game.weather,
        include_bytes!("../../examples/knockdown/mantle.json"),
    )?;
    assert_eq!(plan.report["anchor_boundary"], 1007);
    assert_eq!(mantle.report["anchor_boundary"], 930);
    let mut play = game.playback(&game.take)?;
    play.seek(&game.take, t)?;
    let still = game.prepare(&play, camera, game.scene.size)?;
    let report = game.describe(&play, &still);
    assert_eq!(report["dynamics"]["actors"][0]["down_ticks"], 46);
    assert!(std::sync::Arc::ptr_eq(
        &still.wind,
        &play.physics.as_ref().unwrap().wind(t).unwrap()
    ));
    let mut cloth = 0;
    for (part, joint) in still
        .models
        .draws
        .iter()
        .zip(still.batch.poses.as_chunks::<112>().0)
    {
        let word = |i| f32::from_le_bytes(joint[i..i + 4].try_into().unwrap());
        if part.name() == "mantle" {
            cloth += 1;
            assert_eq!(word(28), 1.);
            assert_eq!(word(92), 0.009);
        } else if word(28) == 1. {
            assert!(matches!(
                part.name(),
                "tunic" | "trouser" | "sleeve" | "gauntlet"
            ));
            assert_eq!(word(92), 0.003);
        } else {
            assert_eq!((word(28), word(92)), (0., 0.));
        }
    }
    assert_eq!(cloth, 4);
    let mut baseline = Playback::new(&game.take)?;
    baseline.seek(&game.take, t)?;
    assert_eq!(baseline.stamp(), play.stamp());
    assert_eq!(baseline.trip.save(), play.trip.save());
    let raw = game.prepare(&baseline, camera, game.scene.size)?;
    assert_eq!(raw.wind.data, still.wind.data);
    assert_ne!(raw.batch.poses, still.batch.poses);
    let zones = |p: &Playback| game.build(p, camera, game.scene.size, Mode::Contact, true);
    assert_eq!(zones(&baseline)?.models.data, zones(&play)?.models.data);
    let rise = clip::Plan::compile(
        &game.take,
        &game.scene,
        game.weather,
        include_bytes!("../../examples/knockdown/rise.json"),
    )?;
    assert_eq!(rise.report["anchor_boundary"], 1163);
    assert_eq!(rise.views.len(), 178);
    let (tick, angle) = game.camera("rise")?;
    play.seek(&game.take, tick)?;
    let pose = game.prepare(&play, angle, game.scene.size)?;
    baseline.seek(&game.take, tick)?;
    assert_eq!(play.trip.save(), baseline.trip.save());
    assert_eq!(play.stamp(), baseline.stamp());
    assert_eq!(
        game.describe(&play, &pose)["dynamics"]["actors"][0]["recovery"]["phase"],
        "rise"
    );
    play.seek(&game.take, 1247)?;
    assert!(play.physics.as_ref().unwrap().report()["actors"][0]["recovery"].is_null());
    play.seek(&game.take, tick)?;
    assert_eq!(
        pose.batch.poses,
        game.prepare(&play, angle, game.scene.size)?.batch.poses
    );
    for &(tick, angle) in plan.views.iter().take_while(|v| v.0 < t) {
        play.seek(&game.take, tick)?;
        if tick.is_multiple_of(7) {
            game.prepare(&play, angle, [640, 360])?;
        }
    }
    play.seek(&game.take, t)?;
    let again = game.prepare(&play, camera, game.scene.size)?;
    assert_eq!(still.batch.poses, again.batch.poses);
    assert_eq!(report, game.describe(&play, &again));
    game.scene.dynamics = None;
    let mut legacy = game.playback(&game.take)?;
    legacy.seek(&game.take, t)?;
    let image = game.prepare(&legacy, camera, game.scene.size)?;
    assert_eq!(raw.batch.poses, image.batch.poses);
    assert!(game.describe(&legacy, &image).get("dynamics").is_none());
    Ok(())
}

#[test]
fn the_guardian_falls_once_and_seeking_rebuilds_the_same_contacts() -> Result<()> {
    let game = Session {
        scene: Scene::read(scene::DEFAULT.as_bytes())?,
        weather: Weather::default(),
        take: Take::load(&Source::Sample)?,
        book: Book::new()?,
    };
    let plan = clip::Plan::compile(
        &game.take,
        &game.scene,
        game.weather,
        include_bytes!("../../examples/knockdown/collapse.json"),
    )?;
    assert_eq!(plan.report["anchor_boundary"], 1258);
    assert_eq!(plan.views.len(), 126);
    let mut play = game.playback(&game.take)?;
    let mut raw = Playback::new(&game.take)?;
    let mut last = Value::Null;
    let (_, camera) = game.camera("collapse")?;
    let mut peak_gap = 0f64;
    let mut feet = None::<[[f64; 3]; 6]>;
    let mut max_step = 0f64;
    for tick in 1257..=1357 {
        play.seek(&game.take, tick)?;
        let state = play.physics.as_ref().unwrap().report();
        let g = &state["guardian"];
        if tick == 1257 {
            assert!(g.is_null());
            let before = game.prepare(&play, camera, game.scene.size)?;
            let live = before
                .models
                .draws
                .iter()
                .filter(|d| d.name() == "claw")
                .map(|d| d.point(V::default()).array().map(f64::from))
                .collect::<Vec<_>>();
            feet = Some(live.try_into().unwrap());
            continue;
        }
        assert_eq!(g["ticks"], tick - 1257);
        assert_eq!(g["bodies"], 21);
        let points: [[f64; 3]; 6] = serde_json::from_value(g["feet_m"].clone())?;
        if let Some(old) = feet.replace(points) {
            for (a, b) in points.iter().zip(old) {
                let distance = (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
                max_step = max_step.max(distance);
            }
        }
        assert!(g["lowest_m"].as_f64().unwrap() > -0.002);
        peak_gap = peak_gap.max(g["max_joint_gap_mm"].as_f64().unwrap());
        match tick {
            1258 => {
                assert_eq!(g["touchdown_ticks"], json!([null, null]));
                assert!(g["shell_m"][1].as_f64().unwrap() > 1.6);
                assert!(g["head_m"][1].as_f64().unwrap() > 1.4);
            }
            1264 => assert_eq!(g["touchdown_ticks"], json!([7, null])),
            1269.. => assert_eq!(g["touchdown_ticks"], json!([7, 12])),
            _ => {}
        }
        if tick == 1271 {
            let frame = game.prepare(&play, camera, game.scene.size)?;
            assert!(!frame.particles.is_empty());
            raw.seek(&game.take, tick)?;
            let contact =
                |p: &Playback| game.build(p, camera, game.scene.size, Mode::Contact, true);
            assert_eq!(contact(&raw)?.models.data, contact(&play)?.models.data);
            assert_ne!(
                game.prepare(&raw, camera, game.scene.size)?.batch.poses,
                frame.batch.poses
            );
        }
        last = state;
    }
    assert!(peak_gap < 3., "maximum joint separation was {peak_gap} mm");
    assert!(max_step < 0.05, "claw moved {max_step} m per tick");
    let g = &last["guardian"];
    assert!(g["shell_m"][1].as_f64().unwrap() < 1.45);
    assert!(g["head_m"][1].as_f64().unwrap() < 1.23);
    assert!(g["feet_m"][1][0].as_f64().unwrap() > 2.8);
    assert!(g["bell_deg"][2].as_f64().unwrap().abs() < 2.);
    let final_pose = game.prepare(&play, camera, game.scene.size)?.batch.poses;
    raw.seek(&game.take, 1357)?;
    assert_eq!(raw.stamp(), play.stamp());
    assert_eq!(raw.trip.save(), play.trip.save());
    play.seek(&game.take, 1257)?;
    assert!(play.physics.as_ref().unwrap().fallen().is_none());
    play.seek(&game.take, 1357)?;
    assert_eq!(last, play.physics.as_ref().unwrap().report());
    assert_eq!(
        final_pose,
        game.prepare(&play, camera, game.scene.size)?.batch.poses
    );
    Ok(())
}

#[test]
fn physical_cape_respects_hitstop_and_preserves_the_plume() -> Result<()> {
    let mut game = Session {
        scene: Scene::read(scene::DEFAULT.as_bytes())?,
        weather: Weather::read("gale")?,
        take: Take::load(&Source::Sample)?,
        book: Book::new()?,
    };
    assert!(game.scene.dynamics.is_some());
    let mut play = game.playback(&game.take)?;
    let first = game.take.marks.contact.unwrap();
    let mut tip = None;
    let mut hem = None;
    let mut saw_plume = false;
    for t in first..=first + 3 {
        play.seek(&game.take, t)?;
        let snap = |s: &Session| s.prepare(&play, s.scene.camera, s.scene.size);
        let with = snap(&game)?;
        let record = game.describe(&play, &with);
        let player = &record["impact_motion"]["fighters"][0];
        assert_eq!(player["swing_lag_ticks"], t - first);
        assert!(
            player["mantle_delta_m"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v.as_f64() == Some(0.))
        );
        saw_plume |= player["plume_delta_m"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_f64() != Some(0.));
        let blade = fighters::describe(&with.models.draws, 0).unwrap()["blade_tip_m"].clone();
        assert!(blade.is_array());
        assert_eq!(tip.get_or_insert(blade.clone()), &blade);
        let next = record["dynamics"]["actors"][0]["hem_m"].clone();
        if let Some(last) = hem.replace(next.clone()) {
            assert_ne!(last, next);
        }
        game.scene.impact.as_mut().unwrap().mantle_percent = 0;
        assert_eq!(with.batch.poses, snap(&game)?.batch.poses);
        game.scene.impact.as_mut().unwrap().mantle_percent = 100;
    }
    assert!(saw_plume);
    Ok(())
}

#[test]
fn dynamics_settings_are_bounded() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(SCENE)?;
    for config in [
        json!({"wind_percent":201,"impulse_percent":50}),
        json!({"wind_percent":0,"impulse_percent":1000}),
        json!({"wind_percent":120,"impulse_percent":0,"mass":4}),
        json!({"wind_percent":-10,"impulse_percent":1}),
    ] {
        scene["dynamics"] = config;
        assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    }
    Ok(())
}
