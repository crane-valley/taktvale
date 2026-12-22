use super::*;
use crate::session::metres;

fn args(words: &str) -> Vec<String> {
    words.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn reject_ambiguous_or_ineffective_output_options() {
    for bad in [
        "probe 35 --focus hearth",
        "probe 35 --focus depot",
        "play --practice --cedar",
        "play --cedar --hearth",
        "play --cedar --practice",
        "play --practice --hearth",
        "play --hearth --practice",
        "play --seat 0",
        "play --seat 5",
        "smoke --fps 121",
        "play --fps 0",
        "host 0 1",
        "host 0 2,3,2",
        "host 0 2,",
        "host 0 0",
        "host 0 2 --stop 99 --start 99",
        "host 0 2 --stop 181",
        "host 0 2 --host player",
        "host 0 2 --seat 1",
        "join 0 1",
        "join 101 0",
        "join 101 4 --seat 4",
        "join 100 4 --stop 5",
        "join 100 2 --start 180",
        "join 100 3 --smoke --fps 30",
        "play --guide",
        "play --background-fps 2",
        "host 0 2 --background-fps 11",
        "join 123 2 --background-fps 0",
        "join 123 2 --background-fps 4 --smoke",
        "play --stop 3",
        "smoke --smoke",
        "play --samples 2",
        "smoke --samples 4 --samples 1",
        "shot 0 scene.png --samples 8",
        "probe 0 --samples 0",
        "coverage 0 --samples 1",
        "coverage 0 --size hd",
        "coverage 0 --seat 3",
        "profile 180 2",
        "profile 0 0",
        "profile 4294967295 2",
        "profile 0 241 --practice",
        "profile 0 2 --fps 30",
        "profile 0 2 --save unwanted.json",
        "play --fps 30 --fps 60",
        "probe 0 --host offline",
        "probe 0 --host player",
        "play --distance NaN",
        "play --distance 1.5",
        "probe 0 --size 720",
        "smoke --size 1080",
        "smoke --fps 20",
        "probe 0 --seat 2",
        "probe 0 --warp",
        "probe 0 --debug",
        "probe 0 --resume",
        "shot 0 bad.json",
        "play --practice --practice",
        "play --start 181",
        "play --resume",
        "play --focus seat3",
        "play --save bad.png",
        "play --practice --take unused",
    ] {
        assert!(Launch::parse(&args(bad)).is_err(), "{bad}");
    }
    assert!(execute(&args("probe 181")).is_err());
}

#[test]
fn sampling_only_changes_the_render_configuration() -> Result<()> {
    assert_eq!(
        Launch::parse(&args("profile 70 111 --hearth --samples 4"))?.mode,
        Mode::Profile(70, 111)
    );
    let config = Launch::parse(&args("coverage 154 --focus fox"))?;
    assert_eq!(config.scene.size, [1280, 720]);
    assert!(!config.scene.overlay);
    let mut old: Value = serde_json::from_str(scene::DEFAULT)?;
    old.as_object_mut().unwrap().remove("samples");
    assert_eq!(Scene::read(&serde_json::to_vec(&old)?)?.samples, 1);
    old["samples"] = json!(4);
    assert_eq!(Scene::read(&serde_json::to_vec(&old)?)?.samples, 4);
    let single = execute(&args("probe 70 --hearth --scene dusk.json --samples 1"))?;
    let mut four = execute(&args("probe 70 --hearth --samples 4 --scene dusk.json"))?;
    assert_eq!(four["scene"]["samples"], 4);
    four["scene"]["samples"] = json!(1);
    assert_eq!(single, four);
    Ok(())
}

#[test]
fn validate_scene_before_building_meshes() -> Result<()> {
    let scene: Value = serde_json::from_str(scene::DEFAULT)?;
    for (path, value) in [
        ("/version", json!(2)),
        ("/camera", json!([])),
        ("/camera/distance", json!(0)),
        ("/camera/elevation", json!(90)),
        ("/camera/azimuth", json!(361)),
        ("/camera/vertical_fov", json!(100)),
        ("/lighting/sun_direction", json!([0, 0, 0])),
        ("/lighting/mist", json!([0, 1, 1.1])),
        ("/lighting/sunlight", json!([-1, 0, 0])),
        ("/lighting/density", json!(-0.1)),
        ("/size", json!([1920, 0])),
        ("/size", json!([4097, 2160])),
        ("/shadow_size", json!(256)),
        ("/samples", json!(2)),
        ("/samples", json!([4])),
        ("/turns_per_second", json!(0)),
        ("/fps", json!(999)),
    ] {
        let mut bad = scene.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(Scene::read(&serde_json::to_vec(&bad)?).is_err(), "{path}");
    }
    let mut bad = scene;
    bad["unknown"] = Value::Null;
    assert!(Scene::read(&serde_json::to_vec(&bad)?).is_err());
    assert!(Scene::read(&[b' '; 16385]).is_err());
    Ok(())
}

#[test]
fn camera_and_animated_meshes_rebuild_at_every_edit_boundary() -> Result<()> {
    let config = Launch::parse(&args("play --path"))?;
    let scene = config.scene;
    let mut live = Session::open(&config.source, 0, false, Host::Offline)?;
    for tick in [0, 7, 8, 12, 33, 34, 35, 65, 110, 180] {
        while live.tick() < tick {
            live.step(None)?;
        }
        let seek = Session::open(&config.source, tick, false, Host::Offline)?;
        let assets = actors::draw(&live, None, true);
        assert_eq!(assets.data, actors::draw(&seek, None, true).data, "{tick}");
        assert!(!assets.data.is_empty() && assets.data.len().is_multiple_of(120));
        assert!(
            assets
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .all(|b| f32::from_le_bytes(*b).is_finite())
        );
        assert_eq!(live.take()?, seek.take()?);
        let mut follow = scene;
        follow.camera.focus = Focus::Fox;
        follow.camera.target_offset = [0.; 3];
        let p = metres(seek.world.state.creature, scene::origin(&seek));
        let pixel = follow
            .lens(&seek, scene.size)
            .screen(p, scene.size)
            .unwrap();
        assert!((pixel[0] - 640.).abs() < 0.01 && (pixel[1] - 360.).abs() < 0.01);
        assert!(!hud::draw(&seek, &scene, Some(1), true).data.is_empty());
        follow.overlay = false;
        assert!(hud::draw(&seek, &follow, None, true).data.is_empty());
    }
    assert_eq!(
        live.report()?["replay"]["trace_sha256"],
        "28642adb26d5ee1a2a7adfff5edbb536e4ac7fc00bec2834acf4ffb61a944907"
    );
    Ok(())
}

#[test]
fn hearth_motion_light_and_input_survive_a_seek() -> Result<()> {
    use taktvale_action::crossing::Action;
    let config = Launch::parse(&args("play --hearth --focus hearth"))?;
    let mut game = Session::open(&config.source, 34, false, Host::Offline)?;
    let mut scene = config.scene;
    scene.camera.target_offset = [0.; 3];
    let point = metres(game.world.survival.unwrap().hearth, scene::origin(&game));
    let pixel = scene
        .lens(&game, scene.size)
        .screen(point, scene.size)
        .unwrap();
    for (pos, size) in pixel.into_iter().zip(scene.size) {
        assert!((pos - size as f32 * 0.5).abs() < 0.01);
    }
    game.step(Some((3, Action::Wait)))?;
    assert_eq!(game.notice(4), Some("FIRE LIT"));
    assert_eq!(game.world.state.fire.unwrap().tended_by, Some(4));
    let take = Source::Recording(Box::new(Take::read(&serde_json::to_vec(&game.take()?)?)?));
    let seek = Session::open(&take, 35, false, Host::Offline)?;
    assert!(seek.done() && !seek.mission_complete());
    assert_eq!(
        actors::draw(&game, None, false).data,
        actors::draw(&seek, None, false).data
    );
    let mut cold = mesh::Mesh::default();
    let mut hot = mesh::Mesh::default();
    hearth::draw(&mut cold, point, 35, false);
    hearth::draw(&mut hot, point, 35, true);
    assert!(cold.data.len() < hot.data.len() && hot.data.len() <= 900 * 120);
    assert!(
        hot.data
            .as_chunks::<4>()
            .0
            .iter()
            .all(|b| f32::from_le_bytes(*b).is_finite())
    );
    let after = Session::open(&config.source, 94, false, Host::Offline)?;
    assert!(!after.world.state.fire.unwrap().lit(94));
    assert_ne!(
        hud::draw(&after, &scene, None, true).data,
        hud::draw(&game, &scene, None, true).data
    );
    Ok(())
}

#[test]
fn practice_can_complete_without_an_authored_order() -> Result<()> {
    let launch = Launch::parse(&args("play --practice"))?;
    let mut game = Session::open(&launch.source, 0, false, Host::Offline)?;
    assert_eq!(launch.seat, Some(1));
    use taktvale_action::crossing::Action;
    for _ in 0..8 {
        game.step(None)?;
    }
    assert!(game.world.state.supplies.felled_by.is_none());
    game.step(Some((1, Action::Fell)))?;
    game.step(Some((4, Action::Build)))?;
    assert_eq!(game.world.state.supplies.felled_by, Some(1));
    assert_eq!(game.world.state.supplies.built_by, Some(4));
    assert_eq!(game.notice(1), Some("TIMBER STORED"));
    assert_eq!(game.notice(4), Some("SHELTER BUILT"));
    while !game.world.state.arrived && !game.done() {
        game.step(None)?;
    }
    assert!(game.world.state.arrived);
    let recorded = Source::Recording(Box::new(Take::read(&serde_json::to_vec(&game.take()?)?)?));
    let replay = Session::open(&recorded, recorded.limit(), false, Host::Offline)?;
    assert_eq!(game.take()?, replay.take()?);
    Ok(())
}

#[test]
fn publication_never_replaces_an_existing_file() -> Result<()> {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path = std::env::temp_dir().join(format!("crossing-{}-{id}.json", std::process::id()));
    fresh(&path, "json")?;
    publish(&path, b"first")?;
    assert!(fresh(&path, "json").is_err());
    assert!(publish(&path, b"second").is_err());
    assert_eq!(std::fs::read(&path)?, b"first");
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn recover_only_accepted_play_after_a_display_error() -> Result<()> {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("crossing-error-{}-{id}.json", std::process::id()));
    let open = |mode: &str| {
        Launch::parse(&[
            mode.into(),
            "--save".into(),
            path.to_string_lossy().into_owned(),
        ])
    };
    let launch = open("play")?;
    let mut game = Session::open(&launch.source, 0, false, launch.host)?;
    let failure = || Err(anyhow::anyhow!("Device lost"));
    assert!(finish_session(&launch, &game, failure()).is_err());
    assert!(!path.exists());
    game.step(None)?;
    let smoke = open("smoke")?;
    assert!(finish_session(&smoke, &game, failure()).is_err());
    assert!(!path.exists());
    let error = finish_session(&launch, &game, failure())
        .unwrap_err()
        .to_string();
    assert!(error.contains("Device lost") && error.contains("Saved through tick 1"));
    let take = Take::read(&std::fs::read(&path)?)?;
    assert_eq!(take.ticks(), 1);
    game.step(None)?;
    let error = finish_session(&launch, &game, failure())
        .unwrap_err()
        .to_string();
    assert!(error.contains("Device lost") && error.contains("Could not save"));
    assert_eq!(Take::read(&std::fs::read(&path)?)?.ticks(), 1);
    std::fs::remove_file(path)?;
    Ok(())
}

#[test]
fn lamp_faces_are_optional_and_use_bounded_square_maps() -> Result<()> {
    let mut scene: Value = serde_json::from_str(scene::DEFAULT)?;
    scene.as_object_mut().unwrap().remove("lamp_shadow_size");
    assert_eq!(
        Scene::read(&serde_json::to_vec(&scene)?)?.lamp_shadow_size,
        0
    );
    for side in [0, 1, 128, 192, 256, 512, 1024] {
        scene["lamp_shadow_size"] = json!(side);
        assert_eq!(
            Scene::read(&serde_json::to_vec(&scene)?).is_ok(),
            matches!(side, 0 | 128 | 256 | 512)
        );
    }
    Ok(())
}

#[test]
fn cargo_and_pose_rebuild_from_a_take_before_unloading() -> Result<()> {
    let config = Launch::parse(&args("play --cedar --focus depot"))?;
    assert_eq!(config.scene.title.as_str(), "Cedar Run");
    let mut scene = config.scene;
    scene.camera.target_offset = [0.; 3];
    let mut game = Session::open(&config.source, 41, false, Host::Offline)?;
    game.step(None)?;
    assert_eq!(game.notice(3), Some("CARRY TO THE DEPOT"));
    while game.tick() < 58 {
        game.step(None)?;
    }
    let stock = game.world.state.hauling.unwrap();
    assert_eq!(stock.carried, [4, 0, 4, 0]);
    let p = metres(game.world.hauling.unwrap().depot, scene::origin(&game));
    let pixel = scene.lens(&game, scene.size).screen(p, scene.size).unwrap();
    for (pos, size) in pixel.into_iter().zip(scene.size) {
        assert!((pos - size as f32 * 0.5).abs() < 0.01);
    }
    let take = Source::Recording(Box::new(Take::read(&serde_json::to_vec(&game.take()?)?)?));
    let mut seek = Session::open(&take, 58, true, Host::Offline)?;
    for at in [58, 66, 78, 79, 86, 87, 97, 178, 179, 248] {
        while game.tick() < at {
            game.step(None)?;
            seek.step(None)?;
        }
        assert_eq!(game.world, seek.world);
        assert_eq!(
            actors::draw(&game, None, false).data,
            actors::draw(&seek, None, false).data
        );
        if at == 79 {
            assert_eq!(seek.notice(3), Some("WOOD DELIVERED"));
        }
    }
    assert!(game.world.state.goals_met());
    Ok(())
}

#[test]
fn carried_geometry_is_bounded_and_finite_even_with_large_stocks() -> Result<()> {
    let config = Launch::parse(&args("play --cedar"))?;
    let mut game = Session::open(&config.source, 58, false, Host::Offline)?;
    let draw = |g: &Session<'_>| actors::draw(g, None, false).data;
    game.world.state.hauling.as_mut().unwrap().carried = [0; 4];
    let empty = draw(&game);
    for load in 1..=4 {
        game.world.state.hauling.as_mut().unwrap().carried = [load; 4];
        let held = draw(&game);
        assert_ne!(empty, held);
        assert!(
            held.as_chunks::<4>()
                .0
                .iter()
                .all(|b| f32::from_le_bytes(*b).is_finite())
        );
    }
    game.world.state.hauling.as_mut().unwrap().at_log = 8;
    game.world.state.supplies.timber = 8;
    let piles = draw(&game);
    game.world.state.hauling.as_mut().unwrap().at_log = u16::MAX;
    game.world.state.supplies.timber = u16::MAX;
    assert_eq!(piles, draw(&game));
    Ok(())
}
