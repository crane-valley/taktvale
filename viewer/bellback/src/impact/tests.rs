use super::*;
use crate::{Book, Mode, Playback, Scene, Session, Source, Take, Weather, clip::Plan, fighters};

#[test]
fn bounded_release_is_monotone_and_cannot_straddle_another_window() {
    for span in 0..=3 * MAX_HITSTOP {
        for setting in 0..=MAX_HITSTOP {
            for heavy in [false, true] {
                let expected = if heavy { setting } else { setting.div_ceil(2) }.min(span / 2);
                let mut last = 0;
                for age in 0..=16 {
                    let stop = Stop { age, span, heavy };
                    let lag = stop.lag(setting);
                    assert!(lag <= age && lag <= setting);
                    if age <= expected {
                        assert_eq!(lag, age);
                    }
                    if age >= span {
                        assert_eq!(lag, 0);
                    }
                    let pose = age - lag;
                    assert!((last..=last + 2).contains(&pose));
                    last = pose;
                }
            }
        }
    }
}

fn session() -> Result<Session> {
    let mut scene = Scene::read(include_bytes!("../../examples/guardian.json"))?;
    scene.impact = Some(Style {
        hitstop_ticks: 3,
        mantle_percent: 100,
        plume_percent: 100,
        dust_percent: 100,
    });
    scene.fighter_motion = Some(Default::default());
    Ok(Session {
        take: Take::load(&Source::Sample)?,
        scene,
        weather: Weather::default(),
        book: Book::new()?,
    })
}

#[test]
fn player_holds_the_confirmed_sample_and_resumes_at_the_next_damage_window() -> Result<()> {
    let mut game = session()?;
    let mut playback = Playback::new(&game.take)?;
    let style = game.scene.impact.unwrap();
    let first = game.take.marks.contact.unwrap();
    let mut contact = None;
    let mut next = None;
    for t in first..=first + 16 {
        playback.seek(&game.take, t)?;
        let held = game.prepare(&playback, game.scene.camera, game.scene.size)?;
        let armed = fighters::describe(&held.models.draws, 0).unwrap();
        let record = game.describe(&playback, &held);
        let lag = record["impact_motion"]["fighters"][0]["swing_lag_ticks"]
            .as_u64()
            .unwrap();
        assert_eq!(record["impact_motion"]["fighters"][1]["swing_lag_ticks"], 0);
        if t <= first + 3 {
            assert_eq!(lag, u64::from(t - first));
            assert_eq!(contact.get_or_insert(armed.clone()), &armed);
            assert_eq!(record["impacts"][0]["age"], t - first);
        }
        let hit = playback
            .checks
            .iter()
            .find(|check| check.result == Decision::Hit && check.candidate.attacker == 0);
        if let Some(check) = hit {
            assert_eq!(lag, 0, "a fresh contact must use the live sample");
            if t > first {
                assert_eq!(check.candidate.window, 2);
                next = Some(t);
            }
        }
        game.scene.impact = None;
        let live = game.prepare(&playback, game.scene.camera, game.scene.size)?;
        let live_record = game.describe(&playback, &live);
        let zones = game.build(
            &playback,
            game.scene.camera,
            game.scene.size,
            Mode::Contact,
            true,
        )?;
        let moving = fighters::describe(&live.models.draws, 0).unwrap();
        assert_eq!(armed["blade_tip_m"] == moving["blade_tip_m"], lag == 0);
        assert_eq!(live.wind.data, held.wind.data);
        for key in [
            "trace", "state", "fight", "camera", "checks", "impacts", "events",
        ] {
            assert_eq!(record[key], live_record[key], "{key} at {t}");
        }
        game.scene.impact = Some(style);
        let fresh = game.build(
            &playback,
            game.scene.camera,
            game.scene.size,
            Mode::Contact,
            true,
        )?;
        assert_eq!(zones.models.data, fresh.models.data);
        assert!(fresh.particles.is_empty());
        if next.is_some_and(|start| t == start + 1) {
            assert_eq!(lag, 1, "the second window can start another hold");
            break;
        }
    }
    assert!(next.is_some());
    Ok(())
}

#[test]
fn placed_clip_samples_the_same_holds_beyond_the_exact_float_clock() -> Result<()> {
    use taktvale_action::{
        frontier::crew::{Placement, Recording},
        space3::{Position, WorldAnchor, WorldTick},
    };
    let game = session()?;
    let placement = Placement {
        anchor: WorldAnchor::new(Position::from_parts([987, 0, -654], [0; 3]).unwrap()),
        first_tick: WorldTick((1u64 << 53) + 1),
    };
    let journal = game.take.local().verify().map_err(anyhow::Error::msg)?;
    let placed = Take::from_recording(Recording::capture(journal, Some(placement))?, false)?;
    let mut scene = Scene::read(include_bytes!("../../examples/fighters.json"))?;
    scene.impact = game.scene.impact;
    let compile = |take| {
        Plan::compile(
            take,
            &scene,
            game.weather,
            include_bytes!("../../examples/attack.json"),
        )
    };
    let base = compile(&game.take)?;
    let plan = compile(&placed)?;
    let frames = |plan: &Plan| plan.report["frames"].as_array().unwrap().len();
    assert_eq!(frames(&base), frames(&plan));
    let mut delayed = false;
    for i in 0..frames(&plan) {
        let a = &base.report["frames"][i];
        let b = &plan.report["frames"][i];
        let t = a["boundary"].as_u64().unwrap();
        assert_eq!(b["world_tick"], (placement.first_tick.0 + t).to_string());
        for field in [
            "boundary",
            "state",
            "trace",
            "swing_lag_ticks",
            "guardian_lag_ticks",
        ] {
            assert_eq!(a[field], b[field]);
        }
        delayed |= b["swing_lag_ticks"][0] == 3;
    }
    assert!(delayed);
    Ok(())
}

#[test]
fn guardian_tracks_hold_once_per_sweep_including_sparse_clips() -> Result<()> {
    let game = session()?;
    let mut play = Playback::new(&game.take)?;
    for fps in [20, 60] {
        let request = json!({
            "version":1,"anchor":"event","shot":"sweep","fps":fps,"frames_before":1,
            "frames_after":24,"arc_degrees":0,"distance_change_m":0
        });
        let plan = Plan::compile(
            &game.take,
            &game.scene,
            game.weather,
            &serde_json::to_vec(&request)?,
        )?;
        let mut contact = None;
        for (frame, &(t, camera)) in plan.report["frames"]
            .as_array()
            .unwrap()
            .iter()
            .zip(&plan.views)
        {
            play.seek(&game.take, t)?;
            let image = game.prepare(&play, camera, game.scene.size)?;
            let record = game.describe(&play, &image);
            let lag = record["impact_motion"]["guardian_lag_ticks"]
                .as_u64()
                .unwrap();
            assert_eq!(frame["guardian_lag_ticks"], lag);
            assert_eq!(frame["guardian_motion"], record["guardian_motion"]);
            if (1020..=1023).contains(&t) {
                assert_eq!(lag, u64::from(t - 1020));
                assert_eq!(frame["guardian_motion"]["phase_tick"], 0);
                let visor = image
                    .models
                    .draws
                    .iter()
                    .find(|d| d.name() == "visor")
                    .unwrap();
                let marker = visor.point(taktvale_bellback::math::Z);
                assert_eq!(*contact.get_or_insert(marker), marker);
            } else if !(1020..1029).contains(&t) {
                assert_eq!(lag, 0, "boundary {t}");
            }
        }
    }
    Ok(())
}

#[test]
fn separate_flex_weights_preserve_anchors_and_the_rest_of_the_rig() -> Result<()> {
    let mut game = session()?;
    let mut play = Playback::new(&game.take)?;
    for (t, slot) in [(969, 0), (1005, 2), (1022, 3)] {
        play.seek(&game.take, t)?;
        let disarmed = Style::default();
        game.scene.impact = Some(disarmed);
        let reference = game.prepare(&play, game.scene.camera, game.scene.size)?;
        for (part, style) in [
            (
                "mantle",
                Style {
                    mantle_percent: 100,
                    ..disarmed
                },
            ),
            (
                "hat",
                Style {
                    plume_percent: 100,
                    ..disarmed
                },
            ),
        ] {
            game.scene.impact = Some(style);
            let active = game.prepare(&play, game.scene.camera, game.scene.size)?;
            let mut changed = false;
            assert_eq!(reference.batch.poses.len(), active.batch.poses.len());
            assert!(active.batch.poses.len().is_multiple_of(112));
            let old = reference.batch.poses.as_chunks::<112>().0.iter();
            let new = active.batch.poses.as_chunks::<112>().0;
            for ((a, b), draw) in old.zip(new).zip(&active.models.draws) {
                if a != b {
                    changed = true;
                    assert_eq!(draw.name(), part);
                }
            }
            assert!(changed);
            assert_eq!(
                fighters::describe(&reference.models.draws, slot),
                fighters::describe(&active.models.draws, slot)
            );
            assert_eq!(reference.models.data, active.models.data);
            assert_eq!(reference.wind.data, active.wind.data);
        }
    }
    Ok(())
}

#[test]
fn dust_follows_support_edges_and_reconstructs_without_render_history() -> Result<()> {
    let mut game = session()?;
    let mut play = Playback::new(&game.take)?;
    let mut dense = Playback::new(&game.take)?;
    let style = game.scene.impact.unwrap();
    let camera = game.scene.camera;
    let size = game.scene.size;
    let mut snapshot = None;
    for t in [962, 1001, 1002, 1008, 1018, 1028, 1029, 1008] {
        play.seek(&game.take, t)?;
        game.scene.impact = Some(style);
        let a = game.prepare(&play, camera, size)?;
        let dust = play.impact.actors[2].landing;
        let active = (1002..1028).contains(&t);
        assert_eq!(dust.is_some(), active, "boundary {t}");
        if let Some(l) = dust {
            assert_eq!(l.age, t - 1002);
            assert_eq!(l.at, V(0., 0., -2.));
            assert!((0.9..=1.).contains(&l.strength));
        }
        if (1002..1018).contains(&t) {
            assert!(!a.particles.is_empty());
        }
        if !active {
            assert!(a.particles.is_empty());
        }
        assert!(a.particles.len() <= PLAYERS * 26 * 6 * 40);
        assert!(a.particles.len().is_multiple_of(6 * 40));
        let mut previous = f32::INFINITY;
        for quad in a.particles.as_chunks::<{ 6 * 40 }>().0 {
            let mut center = V::default();
            for vertex in quad.as_chunks::<40>().0 {
                let read =
                    |n: usize| f32::from_le_bytes(vertex[n * 4..n * 4 + 4].try_into().unwrap());
                assert!((0..10).all(|i| read(i).is_finite()));
                assert!((0.0..=1.).contains(&read(9)));
                center = center + V(read(0), read(1), read(2)) * (1. / 6.);
            }
            let depth = a.lens.forward.dot(center - a.lens.eye);
            assert!(depth <= previous + 1e-5);
            previous = depth;
        }
        if t == 1008 {
            let encoding = (&a.models.data, &a.batch.poses, &a.particles);
            let data = (encoding.0.clone(), encoding.1.clone(), encoding.2.clone());
            assert_eq!(&data, snapshot.get_or_insert_with(|| data.clone()));
            dense.seek(&game.take, 999)?;
            for step in 1000..=1008 {
                dense.seek(&game.take, step)?;
                let sample = game.prepare(&dense, camera, size)?;
                if step == t {
                    assert_eq!(sample.batch.poses, a.batch.poses);
                    assert_eq!(sample.particles, a.particles);
                    assert_eq!(sample.models.data, a.models.data);
                }
            }
        }
        game.scene.impact = Some(Style {
            dust_percent: 0,
            ..style
        });
        let b = game.prepare(&play, camera, size)?;
        assert!(b.particles.is_empty());
        assert_eq!(a.batch.poses, b.batch.poses);
        assert_eq!(a.wind.data, b.wind.data);
        if t == 1008 {
            assert_ne!(a.models.data, b.models.data);
        }
    }
    Ok(())
}

#[test]
fn zero_and_legacy_scenes_match_and_dodged_strikes_never_stop() -> Result<()> {
    let mut game = session()?;
    let mut play = Playback::new(&game.take)?;
    let evade =
        crate::branch::Orders::read(&game.take, 3, include_bytes!("../../examples/evade.json"))?;
    play.seek(&game.take, 954)?;
    for t in 954..1024 {
        let mut command = game.take.local().at(t).map_err(anyhow::Error::msg)?;
        command[3] = evade.input(t).unwrap();
        play.advance(command)?;
        if t == 1019 {
            assert!(
                play.checks
                    .iter()
                    .any(|c| c.candidate.target == 3 && c.result == Decision::Dodged)
            );
        }
        if t >= 1019 {
            assert_eq!(play.impact.guardian_lag(game.scene.impact.unwrap()), 0);
        }
    }
    for t in [964, 967, 973, 1002, 1008, 1021, 1045] {
        play.seek(&game.take, t)?;
        game.scene.impact = None;
        let old = game.prepare(&play, game.scene.camera, game.scene.size)?;
        game.scene.impact = Some(Style::default());
        let zero = game.prepare(&play, game.scene.camera, game.scene.size)?;
        assert_eq!(old.models.data, zero.models.data);
        assert_eq!(old.batch.poses, zero.batch.poses);
        assert_eq!(old.wind.data, zero.wind.data);
        assert!(zero.particles.is_empty());
    }
    Ok(())
}

#[test]
fn invalid_impact_controls_fail_before_rendering() -> Result<()> {
    let original = json!(session()?.scene);
    for (field, value) in [
        ("hitstop_ticks", 5),
        ("mantle_percent", 101),
        ("plume_percent", -1),
        ("dust_percent", 200),
        ("unknown", 1),
    ] {
        let mut scene = original.clone();
        scene["impact"][field] = json!(value);
        assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    }
    let mut scene = original;
    scene["impact"]["hitstop_ticks"] = json!(4);
    Scene::read(&serde_json::to_vec(&scene)?)?;
    scene["impact"]["plume_percent"] = json!(1.5);
    assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    Ok(())
}
