use super::*;

#[test]
fn take_control_pause_then_follow_the_exact_recording() -> Result<()> {
    let mission = mission(&[])?;
    assert!(Trip::new(&mission, 4).is_err());
    let mut live = Trip::new(&mission, 2)?;
    live.pilot = Pilot::Local;
    live.button(Key::KeyP)?;
    live.update(Duration::from_millis(100))?;
    assert_eq!((live.tick(), live.at()), (6, 0));
    live.controls.keys.insert(Key::KeyW);
    live.button(Key::KeyE)?;
    live.button(Key::Period)?;
    live.button(Key::Period)?;
    assert_eq!(live.at(), 2);
    live.primary(true);
    live.button(Key::KeyG)?;
    assert_eq!(live.controls.axes(), (0, 0));
    assert!(!live.pressed);
    assert_eq!(live.orders()?, live.game().scripted());
    live.button(Key::KeyP)?;
    live.update(Duration::from_millis(50))?;
    live.button(Key::KeyG)?;
    live.button(Key::KeyQ)?;
    live.update(Duration::from_millis(50))?;
    let log = live.journal.save();
    assert_eq!(log.tick, 8);
    assert_eq!(
        log.at(0).unwrap()[2],
        Input {
            x: 1,
            z: 0,
            button: Button::Use
        }
    );
    assert_eq!(log.at(1).unwrap()[2].button, Button::Wait);
    assert_eq!(log.at(5).unwrap()[2].button, Button::Eat);
    let mut replay = Trip::new(&mission, 0)?;
    replay.record = Some(&log);
    replay.pilot = Pilot::Replay;
    replay.button(Key::KeyG)?;
    replay.primary(true);
    replay.drag(0.7, 0.);
    replay.update(Duration::from_secs(1))?;
    assert_eq!(live.game().report(), replay.game().report());
    assert!(replay.done() && replay.paused && !replay.finished_run());
    assert!(replay.seek(9).is_err());
    assert!(replay.seek(0).is_err());
    Ok(())
}

#[test]
fn watching_and_rejoining_during_battle_keep_every_admitted_command() -> Result<()> {
    let mission = mission(&[])?;
    let mut live = Trip::new(&mission, 0)?;
    live.seek(901)?;
    assert!(live.fighting() && live.locked);
    live.pilot = Pilot::Local;
    live.drag(0.1, 0.);
    assert!(!live.locked);
    live.button(Key::KeyL)?;
    assert!(live.locked);
    for (k, b) in [
        (Key::ShiftLeft, Button::Dodge),
        (Key::Space, Button::Jump),
        (Key::KeyK, Button::Heavy),
    ] {
        live.button(k)?;
        let cmd = live.orders()?;
        assert_eq!(cmd[0].button, b);
        live.advance(cmd)?;
    }
    live.primary(true);
    live.controls.keys.insert(Key::KeyW);
    live.seek(949)?;
    live.blur();
    live.button(Key::KeyG)?;
    live.seek(1263)?;
    let checkpoint = live.journal.save();
    let mut fresh = Trip::new(&mission, 3)?;
    fresh.record = Some(&checkpoint);
    fresh.seek(checkpoint.tick)?;
    fresh.record = None;
    assert!(fresh.fighting());
    assert_eq!(fresh.journal.save(), checkpoint);
    for i in [1263, 1370, 2201] {
        live.seek(i)?;
        fresh.seek(i)?;
        assert_eq!(live.journal.save(), fresh.journal.save());
        assert_eq!(live.center(), fresh.center());
        assert_eq!(live.feet(0), fresh.feet(0));
        assert_eq!(live.feet(1), fresh.feet(1));
    }
    Ok(())
}

#[test]
fn hidden_playthrough_finishes_at_the_unpadded_boundary() -> Result<()> {
    let mission = mission(&[])?;
    let mut live = Trip::new(&mission, 0)?;
    live.march = true;
    for _ in 0..2000 {
        live.update(Duration::ZERO)?;
        if live.finished_run() {
            break;
        }
    }
    let log = live.journal.save();
    assert_eq!(log.tick, 3791);
    assert_eq!(
        log.state,
        "b170dabdd83dba5dabec5f2d99f9b6b3f3ac0648b6d8e99c27f4d934d5cfcfa0"
    );
    assert_eq!(
        log.trace,
        "055c983e4209a61c9b3e0b2acebaae388f181b4419a54a46dd520f6e83e6e86a"
    );
    assert_eq!(live.game().report(), log.verify().unwrap().game().report());
    Ok(())
}

#[test]
fn camera_and_rendered_surfaces_match_the_shared_chart() -> Result<()> {
    let mission = mission(&[])?;
    let mut trip = Trip::new(&mission, 0)?;
    for i in [0, 1, 14, 377, 466, 901, 964, 3425, 3525, 3791] {
        trip.seek(i)?;
        for j in 0..4 {
            trip.slot = j;
            if !trip.fighting() {
                let at = trip.game().state().team[j].at;
                let y = mission.land.elevation(at) as f32 / 100.;
                assert!((trip.feet(j).1 - y).abs() < 0.012);
            }
            for k in 0..12 {
                trip.camera.azimuth = std::f32::consts::TAU * k as f32 / 12.;
                let lens = trip.camera_view(16. / 9.);
                assert!(lens.eye.1 > trip.chart.ground(lens.eye.0, lens.eye.2).max(0.));
                assert!(lens.forward.length() > 0.99);
                assert!(lens.right.length() > 0.99);
            }
        }
        trip.slot = 0;
        let lens = trip.camera_view(16. / 9.);
        assert!(!trip.panel(lens).0.is_empty());
    }
    let before = trip.journal.save();
    trip.frame(trip.camera_view(16. / 9.), true, true, |f| {
        assert!(!f.overlay.is_empty());
        Ok(())
    })?;
    assert_eq!(before, trip.journal.save());
    Ok(())
}

#[test]
fn attack_wind_replays_even_if_no_intermediate_frame_was_drawn() -> Result<()> {
    let m = mission(&[])?;
    let mut live = Trip::new(&m, 0)?;
    live.seek(901)?;
    let mut seen = std::collections::BTreeMap::new();
    let mut first = None;
    let mut snapshots = vec![];
    let mut grid = crate::wind::Volume::default();
    let weather = crate::wind::Weather::read("combat")?;
    while live.fighting() {
        live.seek(live.at() + 1)?;
        if !live.fighting() {
            break;
        }
        let mut local = live
            .battle
            .compose(live.game().hunt(), 0, Mode::Colour, false);
        let hit = local.gusts.iter().any(|g| g.kind == "contact");
        let mut sample = false;
        if hit {
            first.get_or_insert(live.at());
        }
        for g in &local.gusts {
            if let std::collections::btree_map::Entry::Vacant(v) = seen.entry(g.kind) {
                v.insert(live.at());
                sample = true;
            }
        }
        if sample {
            local.offset_actors(live.den());
            let t = live.at();
            grid.refresh(weather, t as f32 / 60., live.den(), &local.gusts);
            assert!(grid.data.iter().any(|q| q[..3] != [0; 3]));
            snapshots.push((t, local.gusts, grid.data.clone()));
        }
    }
    assert_eq!(first, Some(964));
    assert_eq!(
        seen.keys().copied().collect::<Vec<_>>(),
        ["blade", "contact", "crash", "ripple", "sweep"]
    );
    let save = live.journal.save();
    let mut review = Trip::new(&m, 2)?;
    review.record = Some(&save);
    for (t, expected, bytes) in snapshots {
        review.seek(t)?;
        review.frame(review.camera_view(16. / 9.), false, true, |f| {
            assert_eq!(f.moving.gusts, expected);
            grid.refresh(weather, f.seconds, f.focus, &f.moving.gusts);
            assert_eq!(grid.data, bytes);
            Ok(())
        })?;
    }
    review.seek(save.tick)?;
    assert_eq!(live.game().digest(), review.game().digest());
    assert_eq!(live.game().trace(), review.game().trace());
    Ok(())
}

#[test]
fn swinging_out_of_reach_moves_air_without_a_hit() -> Result<()> {
    let m = mission(&[])?;
    let mut live = Trip::new(&m, 0)?;
    live.seek(901)?;
    let hp = live.game().hunt().state().boss.hp;
    let mut wakes = Vec::new();
    for i in 0..42 {
        let mut commands = [Input::default(); 4];
        if i == 0 {
            commands[0].button = Button::Heavy;
        }
        live.advance(commands)?;
        let mesh = live
            .battle
            .compose(live.game().hunt(), 0, Mode::Colour, false);
        assert_eq!(live.game().hunt().state().boss.hp, hp);
        assert!(!mesh.gusts.iter().any(|g| g.kind == "contact"));
        assert!(mesh.sources.is_empty());
        if let Some(blade) = mesh.gusts.iter().find(|g| g.kind == "blade") {
            wakes.push(blade.speed);
        }
    }
    assert!(wakes.len() >= 6);
    assert!(wakes.last() < wakes.first());
    Ok(())
}

#[test]
fn cooking_and_contact_follow_recorded_birth_times() -> Result<()> {
    use crate::particles::Trigger;
    let mission = mission(&[])?;
    let mut trip = Trip::new(&mission, 0)?;
    for tick in [465, 466, 504, 505, 963, 964, 965] {
        trip.seek(tick)?;
        trip.frame(trip.camera_view(16. / 9.), false, false, |f| {
            let emitters = &f.moving.sources;
            let age = |kind| emitters.iter().find(|s| s.kind == kind).map(|s| s.elapsed);
            assert_eq!(age(Trigger::Hearth), tick.checked_sub(466));
            assert_eq!(age(Trigger::Steam), tick.checked_sub(505));
            assert_eq!(age(Trigger::Forge), Some(tick + 240));
            if tick == 964 {
                let hit = emitters.iter().find(|s| s.kind == Trigger::Crown).unwrap();
                let wake = f.moving.gusts.iter().find(|g| g.kind == "contact").unwrap();
                assert_eq!(hit.elapsed, 0);
                assert_eq!(hit.at, wake.at);
            }
            if tick < 964 {
                assert!(!emitters.iter().any(|s| s.kind.hit()));
            }
            Ok(())
        })?;
    }
    Ok(())
}
