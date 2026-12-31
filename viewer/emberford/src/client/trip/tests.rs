mod party;

use super::*;
use crate::client::{
    particles::Trigger,
    wind::{Volume, Weather},
};
use std::collections::BTreeMap;

const SIZE: [u32; 2] = [1280, 720];
const WIDE: f32 = 16. / 9.;

fn sample(slot: usize) -> Result<Trip> {
    let look = Look {
        lean: true,
        ..Look::default()
    };
    Trip::new(&mission(&[])?, slot, look)
}

#[test]
fn take_control_pause_then_follow_the_exact_recording() -> Result<()> {
    assert!(sample(4).is_err());
    let mut live = sample(2)?;
    live.pilot = Pilot::Local;
    live.button(Key::P)?;
    live.update(Duration::from_millis(100))?;
    assert_eq!(live.at(), 0);
    live.desk.controls.keys.set(Key::W, true);
    live.button(Key::E)?;
    live.button(Key::Period)?;
    live.button(Key::Period)?;
    assert_eq!(live.at(), 2);
    live.primary();
    live.button(Key::G)?;
    assert_eq!(live.held(), Input::default());
    assert_eq!(live.orders()?, live.game().scripted());
    live.button(Key::P)?;
    live.update(Duration::from_millis(50))?;
    live.button(Key::G)?;
    live.button(Key::Q)?;
    live.update(Duration::from_millis(50))?;
    let log = live.journal.save();
    assert_eq!(log.tick, 8);
    let first = Input {
        x: 1,
        z: 0,
        button: Button::Use,
    };
    assert_eq!(log.at(0).unwrap()[2], first);
    assert_eq!(log.at(1).unwrap()[2].button, Button::Wait);
    assert_eq!(log.at(5).unwrap()[2].button, Button::Eat);
    let mut again = replay(log, 0, live.desk.look)?;
    again.button(Key::G)?;
    again.primary();
    again.desk.camera.orbit(0.7, 0.);
    again.update(Duration::from_secs(1))?;
    assert_eq!(live.game().report(), again.game().report());
    assert!(again.done() && again.desk.paused);
    assert!(again.seek(9).is_err());
    assert!(again.seek(0).is_err());
    Ok(())
}

#[test]
fn watching_and_rejoining_a_fight_keep_every_command() -> Result<()> {
    let mut live = sample(0)?;
    live.seek(901)?;
    assert!(live.fighting() && live.lock.is_some());
    live.pilot = Pilot::Local;
    live.desk.camera.orbit(0.1, 0.);
    live.seek(902)?;
    assert_eq!(live.lock, None);
    live.button(Key::L)?;
    assert!(live.lock.is_some());
    for (key, button) in [
        (Key::ShiftLeft, Button::Dodge),
        (Key::Space, Button::Jump),
        (Key::K, Button::Heavy),
    ] {
        live.button(key)?;
        let orders = live.orders()?;
        assert_eq!(orders[0].button, button);
        live.advance(orders)?;
    }
    live.primary();
    live.desk.controls.keys.set(Key::W, true);
    live.seek(949)?;
    live.button(Key::G)?;
    live.seek(1263)?;
    let checkpoint = live.journal.save();
    let mut fresh = replay(checkpoint.clone(), 3, live.desk.look)?;
    fresh.seek(checkpoint.tick)?;
    fresh.record = None;
    assert!(fresh.fighting());
    assert_eq!(fresh.journal.save(), checkpoint);
    for tick in [1370, 2201] {
        live.seek(tick)?;
        fresh.seek(tick)?;
        assert_eq!(live.journal.save(), fresh.journal.save());
        assert_eq!(live.guardian(), fresh.guardian());
        assert_eq!(live.feet(1), fresh.feet(1));
    }
    Ok(())
}

#[test]
fn the_guide_finishes_the_sample_at_the_recorded_boundary() -> Result<()> {
    let mut live = sample(0)?;
    while !live.done() {
        live.next()?
    }
    let log = live.journal.save();
    assert_eq!(live.game().state().stage, Stage::Won);
    assert_eq!(
        (log.tick, &*log.state, &*log.trace),
        (
            3518,
            "576521525ace057fd266f73a4431007771cb6953e6469c7862e1d5d2bd47b84b",
            "886af01e9d3041c658ac0a953f2fd1eceff8546f69287eaae87d4ff2d7efd457"
        )
    );
    Ok(())
}

#[test]
fn the_camera_and_the_feet_stay_on_the_ground() -> Result<()> {
    let mut trip = sample(0)?;
    for tick in [0, 1, 14, 377, 466, 901, 965, 3152, 3252, 3518] {
        trip.seek(tick)?;
        for slot in 0..4 {
            trip.slot = slot;
            if !trip.fighting() {
                let at = trip.game().state().team[slot].at;
                let y = trip.game().mission().land.elevation(at) as f32 / 100.;
                assert!((trip.feet(slot).1 - y).abs() < 0.012);
            }
            for k in 0..12 {
                trip.desk.camera.azimuth = std::f32::consts::TAU * k as f32 / 12.;
                let lens = trip.lens(WIDE);
                assert!(lens.eye.1 > trip.chart.ground(lens.eye.0, lens.eye.2).max(0.));
                assert!(lens.forward.length() > 0.99 && lens.right.length() > 0.99);
            }
        }
        trip.slot = 0;
        assert!(!panel::draw(&trip, trip.lens(WIDE), SIZE).0.is_empty());
    }
    let before = trip.journal.save();
    trip.frame(trip.lens(WIDE), Mode::Colour, SIZE, |f| {
        assert!(!f.overlay.is_empty());
    })?;
    assert_eq!(before, trip.journal.save());
    Ok(())
}

#[test]
fn attack_wind_replays_even_if_no_frame_in_between_was_drawn() -> Result<()> {
    let mut live = sample(0)?;
    live.seek(901)?;
    let (mut seen, mut shots, mut first) = (BTreeMap::new(), vec![], None);
    let mut grid = Volume::default();
    let weather = Weather::read("combat")?;
    while live.fighting() {
        live.next()?;
        if !live.fighting() {
            break;
        }
        let hunt = live.game().hunt();
        let mut local = live.battle.compose(hunt, 0, Mode::Colour, false);
        local.offset_actors(live.den());
        let at = live.at();
        if local.gusts.iter().any(|g| g.kind == "contact") {
            first.get_or_insert(at);
        }
        let known = seen.len();
        for gust in &local.gusts {
            seen.entry(gust.kind).or_insert(at);
        }
        if seen.len() > known {
            grid.refresh(weather, at as f32 / 60., live.feet(0), &local.gusts);
            assert!(grid.data.iter().any(|cell| cell[..3] != [0; 3]));
            shots.push((at, local.gusts, grid.data.clone()));
        }
    }
    assert_eq!(first, Some(965));
    let kinds: Vec<_> = seen.into_keys().collect();
    assert_eq!(kinds, ["blade", "contact", "crash", "ripple", "sweep"]);
    let mut again = replay(live.journal.save(), 0, live.desk.look)?;
    for (tick, gusts, cells) in shots {
        again.seek(tick)?;
        again.frame(again.lens(WIDE), Mode::Colour, SIZE, |f| {
            assert_eq!(f.moving.gusts, gusts);
            grid.refresh(weather, f.seconds, f.focus, &f.moving.gusts);
            assert_eq!(grid.data, cells);
        })?;
    }
    Ok(())
}

#[test]
fn swinging_out_of_reach_moves_air_without_a_hit() -> Result<()> {
    let mut live = sample(0)?;
    live.seek(901)?;
    let hp = live.game().hunt().state().boss.hp;
    let mut wakes = Vec::new();
    for i in 0..42 {
        let mut commands = [Input::default(); 4];
        if i == 0 {
            commands[0].button = Button::Heavy;
        }
        live.advance(commands)?;
        let hunt = live.game().hunt();
        let mesh = live.battle.compose(hunt, 0, Mode::Colour, false);
        assert_eq!(hunt.state().boss.hp, hp);
        assert!(!mesh.gusts.iter().any(|g| g.kind == "contact"));
        assert!(mesh.sources.is_empty());
        let blade = mesh.gusts.iter().find(|g| g.kind == "blade");
        wakes.extend(blade.map(|g| g.speed));
    }
    assert!(wakes.len() >= 6);
    assert!(wakes.last() < wakes.first());
    Ok(())
}

#[test]
fn cooking_and_contact_follow_recorded_birth_times() -> Result<()> {
    let mut trip = sample(0)?;
    for tick in [465, 466, 504, 505, 964, 965, 966] {
        trip.seek(tick)?;
        let m = trip.compose(trip.lens(WIDE), Mode::Colour, false)?;
        let age = |kind| m.sources.iter().find(|s| s.kind == kind).map(|s| s.elapsed);
        if !trip.fighting() {
            assert_eq!(age(Trigger::Hearth), tick.checked_sub(466));
            assert_eq!(age(Trigger::Steam), tick.checked_sub(505));
            assert_eq!(age(Trigger::Forge), Some(tick + 240));
        }
        if tick == 965 {
            let hit = m.sources.iter().find(|s| s.kind == Trigger::Shell).unwrap();
            let wake = m.gusts.iter().find(|g| g.kind == "contact").unwrap();
            assert_eq!((hit.elapsed, hit.at), (0, wake.at));
        } else if tick < 965 {
            assert!(!m.sources.iter().any(|s| s.kind.hit()));
        }
    }
    Ok(())
}
