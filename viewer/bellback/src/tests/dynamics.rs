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
    play.seek(&game.take, t + 83)?;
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
