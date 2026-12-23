mod cooked;
mod couriers;
mod dynamics;
mod world;

use super::*;
use take::Event;

#[test]
fn story_uses_real_combat_boundaries_and_records_reproducible_poses() -> Result<()> {
    let session = Session {
        scene: Scene::read(scene::DEFAULT.as_bytes())?,
        weather: Weather::read("gale")?,
        take: Take::load(&Source::Sample)?,
        book: Book::new()?,
    };
    let marks = &session.take.marks;
    assert_eq!(
        (marks.entry, marks.last, marks.defeat),
        (Some(901), Some(1357), Some(1258))
    );
    assert_eq!(
        (marks.at(Event::Contact), marks.at(Event::Dodge)),
        (Some(965), Some(951))
    );
    let (t, camera) = session.camera("flare")?;
    assert_eq!(t, 965);
    let mut play = session.playback(&session.take)?;
    assert!(play.seek(&session.take, 900).is_err());
    assert!(play.seek(&session.take, 1358).is_err());
    play.seek(&session.take, t)?;
    let a = session.prepare(&play, camera, session.scene.size)?;
    let snapshot = session.describe(&play, &a);
    assert_eq!(snapshot["fight"]["tick"], 64);
    assert_eq!(snapshot["fight"]["boss"]["hp"], 483);
    assert_eq!(snapshot["events"]["strikes"][0]["damage"], 42);
    assert!(a.models.draws.len() > 40 && a.batch.vertices > 1000);
    play.seek(&session.take, 1357)?;
    assert_eq!(
        play.trip.game().hunt().state().members.map(|m| m.rewards),
        [1; 4]
    );
    play.seek(&session.take, t)?;
    let b = session.prepare(&play, camera, session.scene.size)?;
    assert_eq!(a.models.data, b.models.data);
    assert_eq!(snapshot["impacts"][0]["kind"], "crown");
    let contact = session.build(&play, camera, session.scene.size, Mode::Contact, true)?;
    assert_eq!(contact.batch.vertices, 0);
    assert_eq!(contact.wind.data, a.wind.data);
    assert_eq!(a.batch.poses, b.batch.poses);
    assert_eq!(a.batch.tiles, b.batch.tiles);
    assert_eq!(a.wind.data, b.wind.data);
    assert_eq!(snapshot, session.describe(&play, &b));
    Ok(())
}

#[test]
fn contacts_use_the_same_shot_and_recorded_input_as_the_pose() -> Result<()> {
    let run_at = |command: &str, at: &str| run(&[command, at].map(String::from));
    let contact = run_at("explain", "flare")?;
    assert_eq!(contact, run_at("explain", "965")?);
    let pose = run_at("inspect", "flare")?;
    assert_eq!(pose["last_input"], contact["input"]);
    assert_eq!(pose["trace"], contact["trace"]);
    assert_eq!(pose["state"], contact["state"]);
    assert_eq!(pose["checks"][0], contact["contacts"][0]["check"]);
    assert_eq!(pose["take"]["trace"], contact["end_trace"]);
    assert_eq!(contact["fight_tick"], 63);
    assert_eq!(contact["contacts"][0]["hp_removed"], 42);
    assert!(contact.get("timing").is_none());
    assert!(run_at("explain", "901").is_err());
    assert!(run_at("explain", "1800").is_err());
    assert!(run_at("explain", "missing").is_err());
    Ok(())
}

#[test]
fn an_interrupted_take_cannot_request_a_future_event_or_mask_a_changed_lane() -> Result<()> {
    let take = Take::load(&Source::Sample)?;
    let mut play = Playback::new(&take)?;
    play.seek(&take, 964)?;
    let partial = Take::index(play.trip.save())?;
    let scene = Scene::read(scene::DEFAULT.as_bytes())?;
    assert_eq!(partial.marks.last, Some(964));
    assert!(partial.marks.contact.is_none());
    assert!(
        scene
            .shots
            .iter()
            .find(|s| s.id == "flare")
            .unwrap()
            .resolve(&partial.marks)
            .is_none()
    );
    let mut bad = partial.local().clone();
    bad.lanes[0].replace_range(939..940, "-");
    assert!(Take::index(bad).is_err());
    Ok(())
}

#[test]
fn bound_output_names_sizes_offsets_and_argument_sources() -> Result<()> {
    let original: Value = serde_json::from_str(scene::DEFAULT)?;
    for (field, bad) in [
        ("/size/0", json!(0)),
        ("/leaves", json!(513)),
        ("/sparks", json!(129)),
        ("/seat", json!(4)),
        ("/lighting/toward_sun", json!([0, 0, 0])),
        ("/samples", json!(2)),
        ("/fps", json!(0)),
        ("/fps", json!(241)),
        ("/camera/elevation", json!(90)),
        ("/shots/0/id", json!("../frame")),
        ("/shots/1/id", json!("assembly")),
        ("/shots/0/id", json!("123")),
        ("/shots/2/shift", json!(-3601)),
        ("/shots/2/camera/fov", json!(1)),
        ("/format", json!(0)),
        ("/shots", json!([])),
    ] {
        let mut copy = original.clone();
        *copy.pointer_mut(field).unwrap() = bad;
        assert!(Scene::read(&serde_json::to_vec(&copy)?).is_err(), "{field}");
    }
    assert!(run(&["--save", "a", "--brief", "b", "plan"].map(String::from)).is_err());
    assert!(run(&["inspect", "not-a-shot"].map(String::from)).is_err());
    Ok(())
}

fn road() -> Result<Session> {
    Session::new(
        Take::expedition(&Source::Sample)?,
        Scene::read(include_bytes!("../examples/trail.json"))?,
        Weather::read("breeze")?,
    )
}
#[test]
fn expedition_events_and_repeated_views_follow_the_same_journal() -> Result<()> {
    let course = road()?;
    let isolated = Take::load(&Source::Sample)?;
    assert_eq!(isolated.recording, course.take.recording);
    assert!(isolated.marks.at(Event::Gather).is_none());
    let marks = &course.take.marks;
    for (at, when) in [
        (0, Event::Departure),
        (137, Event::Gather),
        (378, Event::Forge),
        (466, Event::Fire),
        (635, Event::Rally),
        (901, Event::Entry),
        (965, Event::Contact),
        (1258, Event::Defeat),
        (1358, Event::Return),
        (1624, Event::Delivery),
        (1624, Event::End),
    ] {
        assert_eq!(marks.at(when), Some(at));
    }
    assert!(marks.at(Event::Freeze).is_none());
    let mut play = Playback::new(&course.take)?;
    let mut frames = Vec::new();
    for shot in &course.scene.shots {
        let (t, camera) = course.camera(&shot.id)?;
        assert_eq!(
            serde_json::to_value(camera)?,
            serde_json::to_value(shot.camera)?
        );
        play.seek(&course.take, t)?;
        let view = course.prepare(&play, camera, course.scene.size)?;
        let record = course.describe(&play, &view);
        assert!(view.batch.vertices > 0);
        assert!(record["expedition"]["stage"].is_string());
        if shot.id == "hearth" {
            assert_eq!(view.seat, 2);
            assert_eq!(record["impacts"], json!([]));
            assert!(
                record["expedition"]["emitters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|f| f["kind"] == "hearth")
            );
        }
        assert_eq!(record["expedition"]["party"].as_array().unwrap().len(), 4);
        frames.push((t, camera, record, digest(&view.models.data)));
    }
    assert_eq!(&play.trip.save(), course.take.local());
    assert!(play.seek(&course.take, 1625).is_err());
    for (t, camera, record, mesh) in frames.into_iter().rev() {
        play.seek(&course.take, t)?;
        let image = course.prepare(&play, camera, course.scene.size)?;
        assert_eq!(record, course.describe(&play, &image));
        assert_eq!(mesh, digest(&image.models.data));
    }
    Ok(())
}

#[test]
fn the_tour_can_stop_before_an_encounter_or_before_its_first_input() -> Result<()> {
    let game = road()?;
    for till in [0, 346, 466] {
        let mut play = Playback::new(&game.take)?;
        play.seek(&game.take, till)?;
        let partial = Take::scan(play.trip.save(), true)?;
        assert_eq!(partial.marks.at(Event::End), Some(till));
        assert_eq!(partial.marks.at(Event::Entry), None);
        assert!(
            game.scene
                .shots
                .iter()
                .filter(|shot| shot.event == Event::Contact)
                .all(|shot| shot.resolve(&partial.marks).is_none())
        );
        assert!(!partial.marks.visible(till + 1));
        assert!(!partial.marks.contains(till));
        play.seek(&partial, till)?;
        assert!(
            game.prepare(&play, game.scene.camera, game.scene.size)
                .is_ok()
        );
    }
    Ok(())
}

#[test]
fn delivery_and_freeze_are_alternative_endings() -> Result<()> {
    use taktvale_action::frontier::{Input, Journal, Stage};
    let mut mission = road()?.take.local().mission.clone();
    mission.chill_ticks = 15;
    let mut run = Journal::new(mission).map_err(anyhow::Error::msg)?;
    while !run.game().finished() {
        run.step([Input::default(); 4])
            .map_err(anyhow::Error::msg)?;
    }
    let partial = Take::scan(run.save(), true)?;
    assert_eq!(partial.stage, Stage::Frozen);
    assert_eq!(partial.marks.at(Event::Freeze), Some(partial.local().tick));
    assert!(partial.marks.at(Event::Delivery).is_none());
    assert!(partial.marks.at(Event::Entry).is_none());
    let mut tape = Playback::new(&partial)?;
    tape.seek(&partial, partial.local().tick)?;
    assert_eq!(tape.activity.frozen, Some(0));
    assert_eq!(tape.trip.game().state().team[0].warmth, 0);
    Ok(())
}

#[test]
fn expedition_only_focus_needs_a_recorded_action() -> Result<()> {
    let source: Value = serde_json::from_str(include_str!("../examples/trail.json"))?;
    for (where_, value) in [
        ("/expedition", json!(false)),
        ("/camera/focus", json!("event")),
        ("/shots/0/camera/focus", json!("event")),
    ] {
        let mut scene = source.clone();
        *scene.pointer_mut(where_).unwrap() = value;
        assert!(
            Scene::read(&serde_json::to_vec(&scene)?).is_err(),
            "{where_}"
        );
    }
    let mut scene = source;
    scene["shots"][0]["shift"] = json!(-1);
    let scene = Scene::read(&serde_json::to_vec(&scene)?)?;
    let mut session = road()?;
    session.scene = scene;
    assert_eq!(session.plan()["shots"][0]["status"], "outside_recording");
    assert!(session.camera("trailhead").is_err());
    let mut too_wide = session.take.local().mission.clone();
    too_wide.spawn[1][0] = too_wide.spawn[0][0] + 161;
    assert!(taktvale_bellback::journey::extents(&too_wide).is_err());
    Ok(())
}

#[test]
fn pickups_follow_confirmed_turns_through_seeks_and_partial_saves() -> Result<()> {
    let mut game = road()?;
    let mut play = Playback::new(&game.take)?;
    let (_, cam) = game.camera("harvest")?;
    let mut poses = Vec::new();
    for t in [0, 133, 137, 145, 154, 166, 965] {
        play.seek(&game.take, t)?;
        let image = game.prepare(&play, cam, game.scene.size)?;
        let detail = game.describe(&play, &image);
        let actions = detail["expedition"]["pickups"].as_array().unwrap();
        let seat = actions.iter().find(|entry| entry["slot"] == 0);
        match t {
            133 => {
                let a = seat.unwrap();
                assert_eq!(a["phase"], "approach");
                assert!(a["item_m"].is_null() && a["acquired"].is_null());
            }
            137 | 145 | 154 => {
                let a = seat.unwrap();
                assert_eq!(a["acquired"], 137);
                assert_eq!(a["kind"], "timber");
                assert_eq!(a["phase"], if t < 150 { "lift" } else { "stow" });
                assert!(a["glove_uv"].is_array() && a["item_m"].is_array());
            }
            _ => assert!(seat.is_none()),
        }
        let input = play.trip.save();
        let partial = Take::scan(input.clone(), true)?;
        let mut resumed = Playback::new(&partial)?;
        resumed.seek(&partial, t)?;
        let again = game.prepare(&resumed, cam, game.scene.size)?;
        assert_eq!(image.batch.poses, again.batch.poses);
        assert_eq!(digest(&image.models.data), digest(&again.models.data));
        let old = game.scene.pickup.take();
        let idle = game.prepare(&play, cam, game.scene.size)?;
        game.scene.pickup = old;
        assert_eq!(image.batch.poses == idle.batch.poses, actions.is_empty());
        assert_eq!(play.trip.save(), input);
        poses.push((t, digest(&image.batch.poses), digest(&image.models.data)));
    }
    for (tick, joints, mesh) in poses.into_iter().rev() {
        play.seek(&game.take, tick)?;
        let view = game.prepare(&play, cam, game.scene.size)?;
        assert_eq!(digest(&view.batch.poses), joints);
        assert_eq!(digest(&view.models.data), mesh);
    }
    Ok(())
}

#[test]
fn a_contested_pickup_only_gives_the_successful_traveler_a_parcel() -> Result<()> {
    use taktvale_action::frontier::{Button, Effect, Input, Journal};
    let mut game = road()?;
    let mut mission = game.take.local().mission.clone();
    mission.spawn[0] = [2, 14];
    mission.spawn[1] = [4, 14];
    mission.routes[1][0] = mission.routes[0][0].clone();
    let mut journal = Journal::new(mission).map_err(anyhow::Error::msg)?;
    let mut cmd = [Input::default(); 4];
    cmd[0].button = Button::Use;
    cmd[1].button = Button::Use;
    let event = journal.step(cmd).map_err(anyhow::Error::msg)?;
    assert_eq!(event.actions[0].effect, Effect::Gathered);
    assert_eq!(event.actions[1].effect, Effect::Regrowing);
    game.take = Take::scan(journal.save(), true)?;
    let mut play = Playback::new(&game.take)?;
    play.seek(&game.take, 1)?;
    let image = game.prepare(&play, game.scene.camera, game.scene.size)?;
    let values = json!(image.gestures);
    assert_eq!(values.as_array().unwrap().len(), 1);
    assert_eq!(values[0]["slot"], 0);
    assert_eq!(values[0]["acquired"], 1);
    assert!(values[0]["item_m"].is_array());
    assert!(
        game.build(
            &play,
            game.scene.camera,
            game.scene.size,
            Mode::Contact,
            true
        )?
        .gestures
        .is_empty()
    );
    Ok(())
}

#[test]
fn pickup_timing_is_bounded_and_requires_a_trail_scene() -> Result<()> {
    let mut scene = json!(road()?.scene);
    let source = scene["pickup"].clone();
    for (param, value) in [
        ("lift_ticks", json!(0)),
        ("stow_ticks", json!(49)),
        ("crouch_m", json!(0.5)),
        ("approach_m", json!(1)),
        ("scale", json!(99)),
    ] {
        scene["pickup"] = source.clone();
        scene["pickup"][param] = value;
        assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    }
    let mut court = json!(Scene::read(scene::DEFAULT.as_bytes())?);
    court["pickup"] = source;
    assert!(Scene::read(&serde_json::to_vec(&court)?).is_err());
    Ok(())
}

#[test]
fn gear_sources_track_each_success_independently_of_the_camera_seat() -> Result<()> {
    use taktvale_action::frontier::{Effect, Kind};
    let game = road()?;
    let mut play = Playback::new(&game.take)?;
    let mut counts = [0; 4];
    for tick in 1..game.take.marks.entry.unwrap() {
        play.seek(&game.take, tick)?;
        for receipt in play
            .activity
            .actions
            .iter()
            .filter(|a| a.effect == Effect::Gathered)
        {
            let site = receipt.site.unwrap();
            let slot = usize::from(receipt.slot);
            counts[slot] += 1;
            let image = game.prepare(&play, game.scene.camera, game.scene.size)?;
            let hand = image.gestures.iter().find(|g| g.slot == slot).unwrap();
            assert_eq!(hand.site, site);
            assert_eq!(hand.kind, game.take.local().mission.land.sites[site].kind);
            assert_eq!(hand.acquired, Some(tick));
            let p = hand.item_m.unwrap();
            assert!(p.into_iter().all(f32::is_finite));
            let land = &game.take.local().mission.land;
            let origin = land.landmark(Kind::Den);
            let [x, z] = std::array::from_fn(|i| (land.sites[site].at[i] - origin[i]) as f32);
            let timber = hand.kind == Kind::Timber;
            let height = if timber { 0.223 } else { 0.69 };
            let trip = Trip::new(play.trip.game(), slot)?;
            assert_eq!(p, [x, trip.ground(x, z) + height, z]);

            // The first frame belongs to the ground pile. Once raised, the
            // item follows the actual gloves, even for a non-camera seat.
            let mut later = Playback::new(&game.take)?;
            later.seek(&game.take, tick + game.scene.pickup.unwrap().lift_ticks)?;
            let lifted = game.prepare(&later, game.scene.camera, game.scene.size)?;
            let item = lifted.gestures.iter().find(|g| g.slot == slot).unwrap();
            assert_eq!(item.acquired, Some(tick));
            let mut gloves = lifted
                .models
                .draws
                .iter()
                .filter(|draw| draw.name() == "glove")
                .map(|draw| draw.point(V::default()));
            let left = gloves.find(|v| v.array() == item.glove_m).unwrap();
            let grip = if timber {
                let right = gloves.next().unwrap();
                assert!((left - right).length() > 0.2);
                (left + right) * 0.5
            } else {
                left
            };
            let [a, b, c] = item.item_m.unwrap();
            assert!((V(a, b, c) - grip - V(0., 0.066, 0.)).length() < 0.0001);
        }
    }
    assert_eq!(counts, [1, 1, 1, 2]);
    Ok(())
}

#[test]
fn an_escape_cuts_a_native_replay_at_the_end_of_the_attack() -> Result<()> {
    let evade = |frame: &str, slot: &str| {
        run(&["--scene", "examples/fighters.json", "evade", frame, slot].map(String::from))
    };
    let report = evade("recoil", "3")?;
    assert_eq!(report, evade("1020", "3")?);
    let tape = taktvale_action::frontier::Save::read(&serde_json::to_vec(&report["save"])?)
        .map_err(anyhow::Error::msg)?;
    let target = report["boundary"].as_u64().unwrap() as u32;
    let clipped = Take::index(tape)?;
    assert_eq!(clipped.marks.last, Some(1045));
    let mut play = Playback::new(&clipped)?;
    play.seek(&clipped, target)?;
    assert_eq!(play.trip.game().hunt().state().members[3].hp, 100);
    assert!(play.seek(&clipped, 1046).is_err());
    assert!(evade("recoil", "4").is_err());
    assert!(evade("missing", "3").is_err());
    assert!(evade("attack", "3").is_err());
    Ok(())
}
