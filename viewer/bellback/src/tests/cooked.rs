use super::*;
use std::{env, fs, process};
use taktvale_action::{
    frontier::{
        Journal,
        crew::{Placement, Recording},
    },
    space3::{Position, WorldAnchor, WorldTick},
};
use taktvale_expedition::{cook, identity};

#[test]
fn a_binary_guide_indexes_the_same_road_and_fight_in_one_pass() -> Result<()> {
    let guide = Take::expedition(&Source::Sample)?;
    let product = cook(&guide.recording).map_err(anyhow::Error::msg)?;
    let id = identity(&product);
    let loaded = Take::from_product(&product, &id, true)?;
    assert_eq!(guide.recording, loaded.recording);
    assert_eq!(guide.identity(), loaded.identity());
    assert_eq!(guide.marks.subjects, loaded.marks.subjects);
    assert_eq!(guide.marks.attacks, loaded.marks.attacks);
    assert_eq!(guide.marks.land_seed, loaded.marks.land_seed);
    assert_eq!(guide.opening(true), loaded.opening(true));
    let fight = Take::from_product(&product, &id, false)?;
    assert!(fight.marks.route.is_none());
    assert_eq!(fight.opening(false), guide.marks.entry);
    let dir = env::temp_dir().join(format!("tv-bellback-trip-{}", process::id()));
    fs::create_dir(&dir)?;
    let file = dir.join("Cold Signal.tvx");
    fs::write(&file, &product)?;
    let file = file.to_str().unwrap();
    let invoke = |args: &[&str]| run(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let normal = invoke(&["explain", "flare"])?;
    assert_eq!(
        normal,
        invoke(&["--cooked", file, &id, "explain", "flare"])?
    );
    let baseline = invoke(&["startup", "cpu"])?;
    let measured = invoke(&["--cooked", file, &id, "startup", "cpu"])?;
    assert_eq!(measured["boundary"], guide.marks.entry.unwrap());
    assert!(measured["render"].is_null());
    for key in [
        "take",
        "boundary",
        "state",
        "trace",
        "rig_bytes",
        "vertices",
        "size",
        "samples",
    ] {
        assert_eq!(measured[key], baseline[key], "{key}");
    }
    let times = &measured["cpu_us"];
    let parts = [
        "view_and_wind",
        "source_and_replay",
        "bindings_and_rig",
        "seek",
        "image",
    ]
    .map(|name| times[name].as_u64().unwrap());
    let elapsed = times["through_image"].as_u64().unwrap();
    let sum = parts.iter().sum::<u64>();
    assert!((sum..sum + parts.len() as u64).contains(&elapsed));
    assert!(invoke(&["--cooked", file, &"0".repeat(64), "startup", "cpu"]).is_err());
    let mut bad = guide.local().clone();
    bad.trace = "0".repeat(bad.trace.len());
    let replay = dir.join("Changed.json");
    fs::write(&replay, serde_json::to_vec(&bad)?)?;
    let error = invoke(&["--save", replay.to_str().unwrap(), "startup", "cpu"]).unwrap_err();
    assert!(error.to_string().contains("replay_diverged"));
    assert!(invoke(&["startup", "cpu", "--serial"]).is_err());
    assert!(invoke(&["startup", "cpu", "--late-device"]).is_err());
    assert!(invoke(&["startup", "frame", "--late-device", "--serial"]).is_err());
    assert!(invoke(&["startup", "frame", "extra"]).is_err());
    assert!(invoke(&["startup", "present", "--serial", "extra"]).is_err());
    assert!(invoke(&["startup"]).is_err());
    assert!(invoke(&["--cooked", file, "plan"]).is_err());
    assert!(invoke(&["--cooked", file, &"0".repeat(64), "plan"]).is_err());
    assert!(invoke(&["--cooked", file, &id, "--save", file, "plan"]).is_err());
    assert!(invoke(&["--cooked", file, &id, "--project", file, "plan"]).is_err());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "needs a D3D12 device"]
fn captures_match_independent_trip_views() -> Result<()> {
    let dir = env::temp_dir().join(format!("bellback captures {}", process::id()));
    fs::create_dir(&dir)?;
    let mut commands = vec!["captures".to_owned()];
    let mut expected = Vec::new();
    for (name, op, frame) in [("dusk", "zones", "flare"), ("trail", "hud", "900")] {
        let scene = format!("{}/examples/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let original = dir.join(format!("{name}.png"));
        let mut args = ["--scene", &scene, op, frame, original.to_str().unwrap()].map(String::from);
        expected.push(run(&args)?);
        if expected.len() > 1 {
            commands.push("--next".into());
        }
        args[4] = dir.join(format!("set {name}.png")).to_str().unwrap().into();
        commands.extend(args);
    }
    let result = run(&commands)?;
    let captures = result["captures"].as_array().unwrap();
    assert_eq!(captures.len(), expected.len());
    for (capture, mut single) in captures.iter().zip(expected) {
        let mut report = capture["report"].clone();
        assert_eq!(report["render"]["renderer"]["warnings"], 0);
        for v in [&mut single, &mut report] {
            v["render"]["gpu"] = Value::Null;
            for node in v["render"]["renderer"]["device"]["capabilities"]["nodes"]
                .as_array_mut()
                .unwrap()
            {
                node["video_memory"] = Value::Null;
            }
        }
        assert_eq!(report, single);
    }
    for name in ["dusk", "trail"] {
        assert_eq!(
            fs::read(dir.join(format!("{name}.png")))?,
            fs::read(dir.join(format!("set {name}.png")))?
        );
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "needs a D3D12 device"]
fn opening_a_frame_matches_serial_preparation() -> Result<()> {
    for scene in ["dusk", "trail"] {
        let path = format!("{}/examples/{scene}.json", env!("CARGO_MANIFEST_DIR"));
        let mut args = ["--scene", &path, "startup", "frame"]
            .map(String::from)
            .to_vec();
        let automatic = run(&args)?;
        args.push("--late-device".into());
        let late = run(&args)?;
        *args.last_mut().unwrap() = "--serial".into();
        let serial = run(&args)?;
        assert_eq!(serial["render"]["parallel"], false);
        assert_eq!(serial["render"]["pipeline_threads"], 1);
        for other in [&late, &serial] {
            assert_eq!(other["render"]["early_device"], false);
            for key in ["boundary", "take", "state", "trace", "vertices"] {
                assert_eq!(automatic[key], other[key]);
            }
            for key in ["rgba_sha256", "world_bytes"] {
                assert!(!other["render"][key].is_null());
                assert_eq!(automatic["render"][key], other["render"][key]);
            }
            let adapter = |v: &Value| v["render"]["renderer"]["device"]["luid"].clone();
            assert_eq!(adapter(&automatic), adapter(other));
        }
        for sample in [automatic, late, serial] {
            let render = &sample["render"];
            let time = |key: &str| render["us"][key].as_u64().unwrap();
            assert!(time("queue_wait") <= time("resources"));
            assert_eq!(render["queue_worker"], false);
            assert_eq!(time("queue_wait"), time("create_command_queue"));
            let parts = [
                "validation",
                "dxgi_factory",
                "adapter_selection",
                "d3d12_create_device",
            ];
            assert!(parts.map(time).iter().sum::<u64>() <= time("platform"));
            assert!((1..=128).contains(&render["device_attempts"].as_u64().unwrap()));
            if render["early_device"] == true {
                assert_eq!(render["parallel"], true);
                assert!(
                    time("platform_start") + time("platform") + time("window")
                        <= time("before_setup")
                );
                assert!(time("environment") + time("platform_wait") <= time("pre_window"));
            } else {
                assert!(time("platform_start") >= time("before_setup"));
                assert_eq!(time("platform"), time("platform_wait"));
                assert!(time("platform") + time("pipelines") <= time("device_and_stage"));
                assert!(time("environment") <= time("setup"));
            }
            assert!(time("resources") + time("pipeline_wait") <= time("device_and_stage"));
            assert!(time("pipelines") <= time("device_and_stage"));
            assert!(time("scene_pipeline") <= time("pipelines"));
            assert!(time("pipeline_owner") <= time("pipelines"));
            assert_eq!(
                render["pipeline_cache"]["threads"],
                render["pipeline_threads"]
            );
            if render["pipeline_threads"] == 1 {
                assert_eq!(time("pipelines"), time("pipeline_wait"));
                assert_eq!(time("pipelines"), time("pipeline_owner"));
            }
            assert!(time("device_and_stage") <= time("setup"));
            assert!(
                time("before_setup") + time("setup") + time("draw") <= time("through_first_frame")
            );
            assert_eq!(render["renderer"]["warnings"], 0);
        }
    }
    Ok(())
}

#[test]
fn a_placed_mid_fight_prefix_opens_on_the_same_input_and_keeps_the_clock() -> Result<()> {
    let base = Take::expedition(&Source::Sample)?;
    let mut log = Journal::new(base.local().mission.clone()).map_err(anyhow::Error::msg)?;
    let end = base.marks.contact.unwrap();
    for t in 0..end {
        log.step(base.local().at(t).map_err(anyhow::Error::msg)?)
            .map_err(anyhow::Error::msg)?;
    }
    let location = Placement {
        anchor: WorldAnchor::new(Position::new([-9_000_000_000, 42, 1_000_000]).unwrap()),
        first_tick: WorldTick(u64::from(u32::MAX) - 30),
    };
    let prefix = Recording::capture(log, Some(location))?;
    let data = cook(&prefix).map_err(anyhow::Error::msg)?;
    for route in [true, false] {
        let reference = Take::from_recording(prefix.clone(), route)?;
        let take = Take::from_product(&data, &identity(&data), route)?;
        assert_eq!(take.identity(), reference.identity());
        assert_eq!(take.placement, Some(location));
        assert_eq!(take.opening(true), Some(end));
        assert_eq!(take.marks.contact, Some(end));
        let mut player = Playback::new(&take)?;
        player.seek(&take, end)?;
        assert_eq!(player.trip.save(), *prefix.local());
    }
    Ok(())
}
