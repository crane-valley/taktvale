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
        (Some(901), Some(1356), Some(1257))
    );
    assert_eq!(
        (marks.at(Event::Contact), marks.at(Event::Dodge)),
        (Some(964), Some(951))
    );
    let (t, camera) = session.camera("flare")?;
    assert_eq!(t, 964);
    let mut play = Playback::new(&session.take)?;
    assert!(play.seek(&session.take, 900).is_err());
    assert!(play.seek(&session.take, 1357).is_err());
    play.seek(&session.take, t)?;
    let a = session.prepare(&play, camera, session.scene.size)?;
    let snapshot = session.describe(&play, &a);
    assert_eq!(snapshot["fight"]["tick"], 63);
    assert_eq!(snapshot["fight"]["boss"]["hp"], 428);
    assert_eq!(snapshot["events"]["strikes"][0]["damage"], 42);
    assert!(a.models.draws.len() > 40 && a.batch.vertices > 1000);
    play.seek(&session.take, 1356)?;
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
fn an_interrupted_take_cannot_request_a_future_event_or_mask_a_changed_lane() -> Result<()> {
    let take = Take::load(&Source::Sample)?;
    let mut play = Playback::new(&take)?;
    play.seek(&take, 963)?;
    let partial = Take::index(play.trip.save())?;
    let scene = Scene::read(scene::DEFAULT.as_bytes())?;
    assert_eq!(partial.marks.last, Some(963));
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
    let mut bad = partial.tape;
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
