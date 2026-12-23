//! The expedition can be replayed or scrubbed without retaining a renderer.
use super::*;
use taktvale_action::frontier::Input;

fn parts(image: &Image, part: &str) -> Vec<V> {
    image
        .models
        .draws
        .iter()
        .filter(|draw| draw.name() == part)
        .map(|draw| draw.point(V::default()))
        .collect()
}

#[test]
fn every_courier_is_recognizable_without_pickup_choreography() -> Result<()> {
    let mut game = road()?;
    game.scene.pickup = None;
    let mut play = Playback::new(&game.take)?;
    play.seek(&game.take, 756)?;
    let frame = game.prepare(&play, game.scene.camera, game.scene.size)?;
    for crest in ["vixen", "leveret", "hart", "moth"] {
        assert_eq!(parts(&frame, crest).len(), 2, "{crest}");
    }
    for piece in ["wayfarer", "sunshade", "lampion", "satchel"] {
        assert_eq!(parts(&frame, piece).len(), 4, "{piece}");
    }
    assert!(frame.gestures.is_empty());
    assert!(!frame.particles.is_empty());
    assert_eq!(frame.particles.len(), 6 * 40 * frame.models.puffs.len());
    for &bytes in frame.particles.as_chunks::<4>().0 {
        assert!(f32::from_le_bytes(bytes).is_finite());
    }
    let contacts = game.build(
        &play,
        game.scene.camera,
        game.scene.size,
        Mode::Contact,
        true,
    )?;
    assert!(contacts.particles.is_empty() && contacts.models.draws.is_empty());
    play.seek(&game.take, 965)?;
    let court = game.prepare(&play, game.scene.camera, game.scene.size)?;
    assert!(parts(&court, "sunshade").is_empty());
    play.seek(&game.take, 1358)?;
    let back = game.prepare(&play, game.scene.camera, game.scene.size)?;
    assert!(!parts(&back, "sunshade").is_empty());
    Ok(())
}

#[test]
fn a_planted_boot_stays_in_place_and_the_lantern_keeps_moving() -> Result<()> {
    let game = road()?;
    let mut play = Playback::new(&game.take)?;
    let mut previous: Option<Image> = None;
    let mut held = 0;
    for at in 737..=749 {
        play.seek(&game.take, at)?;
        let next = game.prepare(&play, game.scene.camera, game.scene.size)?;
        if let Some(old) = previous {
            let boots = parts(&next, "boot");
            let last = parts(&old, "boot");
            // The observer is drawn first. A stationary companion or the
            // opposite boot must not count as a planted foot on a moving body.
            let travel = (next.focus.unwrap() - old.focus.unwrap()).length();
            if travel > 0.05 && (0..2).any(|i| (boots[i] - last[i]).length() < 0.0001) {
                held += 1;
            }
            let sway = |frame: &Image| {
                let lamp = frame
                    .models
                    .draws
                    .iter()
                    .find(|p| p.name() == "lampion")
                    .unwrap();
                lamp.point(V(0., -0.25, 0.)) - lamp.point(V::default())
            };
            assert!((sway(&old) - sway(&next)).length() > 0.00001);
        }
        previous = Some(next);
    }
    assert!(held >= 4, "{held} held frames");
    Ok(())
}

#[test]
fn work_receipts_and_footprints_rebuild_on_seeks() -> Result<()> {
    let game = road()?;
    let mut play = Playback::new(&game.take)?;
    let mut samples = Vec::new();
    for tick in [
        0, 84, 137, 145, 374, 378, 383, 408, 466, 493, 756, 965, 1358,
    ] {
        play.seek(&game.take, tick)?;
        let original = play.trip.save();
        let view = game.prepare(&play, game.scene.camera, game.scene.size)?;
        assert_eq!(
            parts(&view, "mallet").len(),
            usize::from((374..=383).contains(&tick)),
            "tick {tick}"
        );
        assert_eq!(play.trip.save(), original);
        samples.push((
            tick,
            digest(&view.batch.poses),
            digest(&view.models.data),
            digest(&view.particles),
        ));
    }
    for (tick, poses, geometry, particles) in samples.into_iter().rev() {
        play.seek(&game.take, tick)?;
        let view = game.prepare(&play, game.scene.camera, game.scene.size)?;
        assert_eq!(digest(&view.batch.poses), poses);
        assert_eq!(digest(&view.models.data), geometry);
        assert_eq!(digest(&view.particles), particles);
    }
    Ok(())
}

#[test]
fn the_mallet_strikes_the_workpiece_only_on_the_forge_receipt() -> Result<()> {
    let game = road()?;
    let mut play = Playback::new(&game.take)?;
    let (_, cam) = game.camera("smithy")?;
    let tip = |frame: &Image| {
        frame
            .models
            .draws
            .iter()
            .find(|part| part.name() == "mallet")
            .unwrap()
            .point(V(0., 0.421, -0.204))
    };
    play.seek(&game.take, 377)?;
    play.advance([Input::default(); 4])?;
    let pause = game.prepare(&play, cam, game.scene.size)?;
    assert!(!play.trip.game().state().camp.gear);
    play.seek(&game.take, 377)?;
    play.seek(&game.take, 378)?;
    assert!(play.trip.game().state().camp.gear);
    let strike = game.prepare(&play, cam, game.scene.size)?;
    use taktvale_action::frontier::Kind;
    let land = &play.trip.game().mission().land;
    let forge = land.landmark(Kind::Forge);
    let origin = land.landmark(Kind::Den);
    let [x, z] = std::array::from_fn(|i| (forge[i] - origin[i]) as f32);
    let trip = Trip::new(play.trip.game(), 0)?;
    let contact = V(x, trip.ground(x, z) + 0.63, z);
    assert!(
        (tip(&strike) - contact).length() < 0.095,
        "tip {:?} expected {:?}",
        tip(&strike),
        contact
    );
    assert!(tip(&pause).1 > tip(&strike).1 + 0.05);
    Ok(())
}

#[test]
fn waiting_beside_a_lit_hearth_replays_from_a_partial_save() -> Result<()> {
    let mut game = road()?;
    let mut play = Playback::new(&game.take)?;
    play.seek(&game.take, 466)?;
    for _ in 0..110 {
        play.advance([Input::default(); 4])?;
    }
    let (_, cam) = game.camera("hearth")?;
    let still = game.prepare(&play, cam, game.scene.size)?;
    assert_eq!(parts(&still, "sun_arc").len(), 2);
    let take = Take::scan(play.trip.save(), true)?;
    let mut resume = Playback::new(&take)?;
    resume.seek(&take, 576)?;
    let restored = game.prepare(&resume, cam, game.scene.size)?;
    assert_eq!(still.batch.poses, restored.batch.poses);
    assert_eq!(still.models.data, restored.models.data);
    assert_eq!(still.particles, restored.particles);
    assert_eq!(resume.trip.save(), play.trip.save());
    game.scene.sparks = 0;
    let quiet = game.prepare(&resume, cam, game.scene.size)?;
    assert_eq!(still.batch.poses, quiet.batch.poses);
    assert!(quiet.models.count() < still.models.count());
    assert_eq!(quiet.particles, still.particles);
    Ok(())
}
