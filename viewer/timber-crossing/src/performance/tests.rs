use super::*;
use crate::{Focus, Host, Launch, Source, Take, acting::Acting};
use anyhow::Result;
use std::f32::consts::PI;

fn cedar() -> Result<Launch> {
    Launch::parse(&["play".into(), "--cedar".into()])
}

#[test]
fn interpolation_keeps_discrete_events_on_the_accepted_boundary() -> Result<()> {
    let launch = cedar()?;
    let mut game = Session::open(&launch.source, 0, false, Host::Offline)?;
    assert_eq!(game.picture(0.5), Picture::new(&game));
    let mut changed = [false; 4];
    while !game.done() {
        let a = Picture::new(&game);
        game.step(None)?;
        let b = Picture::new(&game);
        assert_eq!(game.picture(0.), a);
        assert_eq!(game.picture(1.), b);
        for mix in [0.25, 0.5, 1_f32.next_down()] {
            let mid = game.picture(mix);
            assert_eq!(mid.cut, a.cut);
            assert_eq!(mid.build, a.build);
            assert_eq!(mid.cached, a.cached);
            assert_eq!(mid.carried, a.carried);
            assert_eq!(mid.timber, a.timber);
            assert_eq!(mid.light, a.light);
            assert_eq!(mid.lit, a.lit);
            assert!(mid.time() >= a.time() && mid.time() < b.time());
            for i in 0..4 {
                assert_eq!(mid.workers[i].pickup, a.workers[i].pickup);
                assert_eq!(mid.workers[i].unload, a.workers[i].unload);
                assert_eq!(mid.feet[i], a.feet[i].blend(b.feet[i], mix));
            }
            assert_eq!(mid.fox, a.fox.blend(b.fox, mix));
        }
        changed[0] |= a.cut != b.cut;
        changed[1] |= a.build != b.build;
        changed[2] |= a.lit != b.lit;
        changed[3] |= a.carried != b.carried;
    }
    assert!(changed.into_iter().all(|v| v));
    Ok(())
}

#[test]
fn focus_and_geometry_reconstruct_after_seeking_without_touching_the_take() -> Result<()> {
    let mut launch = cedar()?;
    launch.scene.camera.target_offset = [0.; 3];
    let mut guide = Session::open(&launch.source, 0, false, Host::Offline)?;
    for t in [10, 13, 42, 59, 79, 111, 173, 214] {
        while guide.tick() < t {
            guide.step(None)?;
        }
        let before = guide.take()?;
        let take = Source::Recording(Box::new(Take::read(&serde_json::to_vec(&before)?)?));
        let resumed = Session::open(&take, t, true, Host::Dedicated)?;
        let mid = guide.picture(0.375);
        assert_eq!(mid, resumed.picture(0.375));
        for (focus, expected) in [(Focus::Seat1, mid.feet[0]), (Focus::Fox, mid.fox)] {
            launch.scene.camera.focus = focus;
            let scene = &launch.scene;
            assert_eq!(scene.lens_at(&guide, scene.size, &mid).target, expected);
        }
        let original = launch.cast_at(&guide, &launch.scene, None, &mid)?;
        let repeated = launch.cast_at(&resumed, &launch.scene, None, &resumed.picture(0.375))?;
        assert!(original.batch.poses == repeated.batch.poses);
        assert!(original.data == repeated.data);
        assert_eq!(guide.take()?, before);
    }
    Ok(())
}

#[test]
fn the_chop_braces_only_the_feller_and_releases_back_to_the_route() -> Result<()> {
    let launch = cedar()?;
    let mut guide = Session::open(&launch.source, 0, false, Host::Offline)?;
    while guide.cut.is_none() {
        guide.step(None)?;
    }
    let cut = guide.cut.unwrap();
    for _ in 0..4 {
        guide.step(None)?;
    }
    let impact = guide.picture(0.5);
    assert_eq!(impact.age(Some(cut.tick)), Some(CONTACT));
    let (stance, weight) = impact.stance(cut.worker);
    assert!(weight > 0. && (stance - impact.feet[cut.worker]).length() <= 0.4201);
    for i in 0..4 {
        if i != cut.worker {
            assert_eq!(impact.stance(i), (impact.feet[i], 0.));
        }
    }
    for _ in 0..4 {
        guide.step(None)?;
    }
    let released = guide.picture(1.);
    assert_eq!(released.stance(cut.worker), (released.feet[cut.worker], 0.));
    Ok(())
}

#[test]
fn single_turn_cues_last_until_the_next_boundary_and_yaw_takes_the_short_arc() -> Result<()> {
    let launch = cedar()?;
    let sheet = Acting::read(
        br#"{"version":1,"cues":[{"seat":1,"start":120,"end":120,"face":"joy"}]}"#,
        launch.source.mission(),
    )?;
    let game = Session::open(&launch.source, 121, false, Host::Offline)?;
    for (mix, visible) in [
        (0., true),
        (0.625, true),
        (1_f32.next_down(), true),
        (1., false),
    ] {
        assert_eq!(
            sheet.at(&game, &launch.scene, &game.picture(mix))[0].is_some(),
            visible
        );
    }
    let mut first = game.picture(0.);
    let mut now = game.picture(1.);
    first.workers[0].yaw = PI - 0.1;
    now.workers[0].yaw = 0.1 - PI;
    assert!((first.between(now, 0.5).workers[0].yaw - PI).abs() < 1e-5);
    Ok(())
}
