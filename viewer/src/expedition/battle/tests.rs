use super::*;
use std::{thread, time::Instant};
use taktvale_action::party::Host;

const SAMPLE_DIGEST: &str = "3ca8240eda0ae3ebb10103beae6c43c8b78b9233c83b4c9877abc3ab4fdebdfc";

#[test]
fn timebase_and_views_are_not_combat_inputs() -> Result<()> {
    for hz in [30_u64, 60, 144] {
        let mut game = Battle::new(setup(None)?)?;
        game.button(Key::KeyP)?;
        let mut previous = 0;
        for i in 1..=hz * 60 {
            let current = 1_000_000_000 * i / hz;
            if i % hz == 0 {
                game.button(Key::KeyC)?;
                game.button(Key::Digit3)?;
                game.button(Key::KeyK)?;
            }
            game.update(Duration::from_nanos(current - previous))?;
            previous = current;
        }
        assert!(game.paused);
        assert_eq!(game.tick(), 3600);
        assert_eq!(game.timeline.digest(), SAMPLE_DIGEST);
    }
    Ok(())
}

#[test]
fn short_inputs_focus_loss_and_manual_takeover() -> Result<()> {
    let mut game = Battle::new(setup(None)?)?;
    game.button(Key::Tab)?;
    game.primary(true);
    game.primary(false);
    game.update(Duration::from_secs(3))?;
    assert_eq!(game.tick(), 0);
    game.button(Key::KeyN)?;
    assert_eq!(game.timeline.orders(0)?.commands[0].button, Button::Light);
    game.button(Key::KeyN)?;
    assert_eq!(game.timeline.orders(1)?.commands[0].button, Button::Wait);
    game.button(Key::Digit4)?;
    game.controls.keys.insert(Key::KeyK);
    game.button(Key::Space)?;
    game.button(Key::KeyN)?;
    assert_eq!(game.timeline.orders(2)?.commands[3].button, Button::Jump);
    game.button(Key::KeyN)?;
    assert_eq!(game.timeline.orders(3)?.commands[3].button, Button::Heavy);
    game.primary(true);
    game.blur();
    game.button(Key::KeyN)?;
    assert_eq!(game.timeline.orders(4)?.commands[3], Command::default());
    let prefix = game.timeline.fingerprint();
    let mut replay = Battle::new(setup(None)?)?;
    replay.load(game.timeline, false)?;
    replay.primary(true);
    replay.update(Duration::from_millis(250))?;
    assert_eq!(replay.timeline.fingerprint(), prefix);
    assert!(replay.paused);
    replay.button(Key::KeyP)?;
    replay.update(Duration::from_millis(250))?;
    assert_eq!(replay.timeline.fingerprint(), prefix);
    replay.button(Key::KeyR)?;
    assert!(replay.tape.is_none());
    assert_eq!(replay.tick(), 0);
    replay.load(replay_prefix()?, true)?;
    replay.button(Key::ShiftLeft)?;
    replay.step()?;
    assert_eq!(replay.timeline.orders(3)?.commands[0].button, Button::Dodge);
    Ok(())
}

fn replay_prefix() -> Result<Timeline> {
    let mut t = Timeline::new(setup(None)?)?;
    for _ in 0..3 {
        t.commit(Orders::default())?;
    }
    Ok(t)
}

#[test]
fn resume_restores_poses_and_recent_impacts_before_manual_control() -> Result<()> {
    let mut game = Battle::new(setup(None)?)?;
    game.demo = true;
    for _ in 0..143 {
        game.step()?;
    }
    let stride = game.stride;
    let impacts = game.effects.len();
    let moving = game.bodies(Mode::Colour);
    assert!(impacts >= 2);
    let mut resumed = Battle::new(setup(None)?)?;
    resumed.load(game.timeline, true)?;
    assert_eq!(resumed.tick(), 143);
    assert_eq!(resumed.effects.len(), impacts);
    assert_eq!(resumed.stride, stride);
    let restored = resumed.bodies(Mode::Colour);
    assert!(restored.data == moving.data);
    assert_eq!(restored.lights.len(), moving.lights.len());
    for (a, b) in restored.lights.iter().zip(&moving.lights) {
        assert_eq!(
            (a.at, a.radius, a.tint, a.intensity),
            (b.at, b.radius, b.tint, b.intensity)
        );
    }
    let mut spec = setup(None)?;
    spec.ticks = 1;
    spec.offline.clear();
    let mut complete = Timeline::new(spec)?;
    complete.commit(Orders::default())?;
    assert!(resumed.load(complete, true).is_err());
    Ok(())
}

#[test]
fn rendering_windups_strikes_recovery_and_defeat_preserves_history() -> Result<()> {
    let mut game = Battle::new(setup(None)?)?;
    game.demo = true;
    while !game.finished() {
        game.step()?;
        if !matches!(
            game.display_tick(),
            0 | 38 | 62 | 63 | 90 | 118 | 142 | 208 | 355 | 600 | 2620 | 3599
        ) {
            continue;
        }
        let digest = game.timeline.fingerprint();
        for _ in 0..3 {
            for mode in [Mode::Colour, Mode::Depth, Mode::Contact] {
                game.render(mode, 16. / 9., |_| Ok(()))?;
            }
            game.button(Key::KeyC)?;
        }
        assert_eq!(game.timeline.fingerprint(), digest);
    }
    assert_eq!(game.timeline.digest(), SAMPLE_DIGEST);
    Ok(())
}

#[test]
fn connected_display_catches_up_from_a_late_join_and_checks_the_final_digest() -> Result<()> {
    let mut spec = setup(None)?;
    spec.offline.clear();
    spec.ticks = 120;
    let mut host = Host::bind(Timeline::new(spec.clone())?, 0, 2, false)?;
    let port = host.port()?;
    for _ in 0..24 {
        host.advance(None)?;
    }
    let mut game = Battle::new(spec.clone())?;
    game.slot = 1;
    game.net = Some(Net::start(spec, Role::Guest { port, slot: 1 }, true));
    game.network_state = LinkState::Waiting;
    let server = thread::spawn(move || -> Result<_> {
        host.wait_for_players(Duration::from_secs(8))?;
        while !host.timeline().complete() {
            host.advance(None)?;
        }
        Ok(host.timeline().fingerprint())
    });
    let start = Instant::now();
    while !game.connection_over() {
        ensure!(
            start.elapsed() < Duration::from_secs(15),
            "Party presentation stalled"
        );
        game.button(Key::KeyR)?;
        game.button(Key::Tab)?;
        game.button(Key::Digit4)?;
        game.update(Duration::from_millis(90))?;
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(game.timeline.fingerprint(), server.join().unwrap()?);
    assert!(game.network_state == LinkState::Finished);
    assert_eq!(game.slot, 1);
    assert!(!game.paused);
    assert!(!game.timeline.orders(23)?.online[1]);
    assert!(game.timeline.orders(24)?.online[1]);
    game.update(Duration::from_millis(40))?;
    Ok(())
}

#[test]
fn reject_conflicting_sources_and_invalid_seats_before_opening_a_window() {
    for args in [
        "host 456 1",
        "join 0 1",
        "join 456 4",
        "--seat 0 --seat 1",
        "demo --seat 4",
        "--autoplay",
        "capture 3600 .",
        "capture 1 . --scene a --replay b",
        "host 456 2 --seat 1",
    ] {
        let args: Vec<_> = args.split(' ').map(str::to_string).collect();
        assert!(run(&args).is_err());
    }
}

#[test]
fn live_guardian_tracks_all_crown_positions_and_rests_after_defeat() -> Result<()> {
    use crate::math::{X, Z};
    let mut game = Battle::new(setup(None)?)?;
    game.demo = true;
    let mut heights = std::collections::BTreeSet::new();
    let mut spent = false;
    while !game.finished() {
        game.step()?;
        let tick = game.display_tick();
        let hunt = game.timeline.hunt();
        let boss = hunt.state().boss;
        let mut mesh = crate::mesh::Mesh::default();
        beast::draw(&mut mesh, hunt, tick, true, Default::default());
        assert_eq!(mesh.draws.len(), 29);
        for d in &mesh.draws {
            let p = d.point(V::default());
            let [x, y, z] = [X, Y, Z].map(|a| d.point(a) - p);
            assert!(
                x.cross(y).dot(z).abs() > 0.01,
                "singular placement at {tick}"
            );
        }
        if boss.hp > 0 {
            let target = hunt.zones(boss, tick).crown.at;
            heights.insert(target[1]);
            let visor = mesh.draws.iter().find(|d| d.name() == "visor").unwrap();
            assert!((visor.point(V::default()) - units(target)).length() < 1e-5);
            assert!(!mesh.lights.is_empty());
        } else {
            spent = true;
            assert!(mesh.lights.is_empty());
        }
    }
    assert!(spent);
    assert_eq!(heights.len(), 2);
    assert_eq!(game.timeline.digest(), SAMPLE_DIGEST);
    Ok(())
}

#[test]
fn inspect_each_spark_against_the_reported_overlap() -> Result<()> {
    use taktvale_action::hunt::{Decision, Hunt};
    let spec = setup(None)?;
    let mut trace = Hunt::new(spec.clone())?;
    let mut game = Battle::new(spec)?;
    game.demo = true;
    let mut observed = 0;
    while !game.finished() {
        game.step()?;
        let tick = game.display_tick();
        let (_, checks) = trace.inspect(game.timeline.orders(tick)?)?;
        let mut sparks = game.effects.iter().filter(|v| v.tick == tick);
        for check in checks.iter().filter(|c| c.result == Decision::Hit) {
            let hit = sparks.next().unwrap();
            assert_eq!(hit.contact.zone, check.candidate.zone);
            assert_eq!(hit.damage, check.candidate.damage);
            for s in [check.weapon, check.hurt] {
                let d = (hit.contact.point - units(s.at)).length();
                assert!(d <= s.radius as f32 / 4096. + 1e-5);
            }
            observed += 1;
        }
        assert!(sparks.next().is_none());
        if tick == 63 {
            assert!(checks.iter().any(|c| c.result == Decision::AlreadyHit));
        }
        if !checks.is_empty() || !game.effects.is_empty() {
            let drawn = game.bodies(Mode::Colour);
            assert!(drawn.lights.len() <= 8);
            assert!(drawn.count() < 110_000);
            assert!(
                drawn
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|n| f32::from_ne_bytes(*n).is_finite())
            );
        }
    }
    assert!(observed >= 100);
    assert_eq!(game.timeline.digest(), SAMPLE_DIGEST);
    Ok(())
}
