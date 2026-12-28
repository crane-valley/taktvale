use super::*;
use taktvale_observer::wilds::{Plan, SAMPLE, network::record};

fn sample() -> Recording {
    Recording::read(&record::reference(Plan::read(SAMPLE.as_bytes()).unwrap(), 0, 0, 205).unwrap())
        .unwrap()
}
fn brief() -> Vec<u8> {
    include_bytes!("../../examples/three-moments.json").to_vec()
}
fn demo() -> Input {
    serde_json::from_str(include_str!("../../examples/field-trip.json")).unwrap()
}

#[test]
fn act_on_one_hart_and_undo_an_accepted_final_shot() -> Result<()> {
    let film = sample();
    let mut trip = Trip::new(&film, brief())?;
    trip.replay(&demo().steps)?;
    assert!(trip.complete());
    let report = trip.report()?;
    assert_eq!(report["attempts"][1]["verdict"], "early");
    assert_eq!(report["attempts"].as_array().unwrap().len(), 5);
    assert_eq!(
        trip.taken.iter().map(|c| c.tick).collect::<Vec<_>>(),
        [0, 6, 84]
    );
    assert_eq!(trip.taken[2].fov_y, 42.);
    let mut replay = Trip::new(&film, brief())?;
    replay.replay(&trip.steps)?;
    assert_eq!(trip.report()?, replay.report()?);
    trip.act(Action::Shutter)?;
    assert_eq!(trip.attempts.last().unwrap()["verdict"], "complete");
    trip.act(Action::Undo)?;
    assert!(!trip.complete());
    assert_eq!(trip.fit()?, Fit::Ready);
    assert_eq!(trip.cue().tick, 84);
    assert_eq!(trip.cue().fov_y, 42.);
    trip.act(Action::Restart)?;
    assert_eq!(trip.report()?["accepted"], 0);
    assert!(trip.report()?["camera"].is_null());
    assert_eq!(trip.cue().tick, 0);
    Ok(())
}

#[test]
fn missed_attempts_never_change_saved_shots_or_the_observation() -> Result<()> {
    use Action::*;
    let film = sample();
    let summary = film.summary();
    let mut trip = Trip::new(&film, brief())?;
    trip.replay(&[Shutter, Next, Subject(2148008981), Shutter])?;
    assert_eq!(trip.attempts[1]["verdict"], "subject");
    trip.replay(&[Subject(1), Shutter])?;
    assert_eq!(trip.attempts[2]["verdict"], "kind");
    trip.replay(&[Track, Seek(108), Shutter])?;
    assert_eq!(trip.attempts[3]["verdict"], "motion");
    assert_eq!(trip.taken.len(), 1);
    let before = trip.report()?;
    for bad in [Seek(5), Subject(0)] {
        assert!(trip.act(bad).is_err());
        assert_eq!(trip.report()?, before);
    }
    trip.replay(&[First, Back, Cycle, Last, Change])?;
    assert_eq!(trip.notice, "NO LATER CHANGE");
    assert_eq!(film.summary(), summary);
    film.verify()?;
    Ok(())
}

#[test]
fn the_viewfinder_never_publishes_a_lens_outside_the_camera_contract() -> Result<()> {
    use Action::*;
    let film = sample();
    let mut trip = Trip::new(&film, brief())?;
    for key in [Lower, Higher, Wider, Closer, OrbitLeft, OrbitRight] {
        for _ in 0..40 {
            trip.act(key)?;
            trip.cue().camera(&film)?;
        }
        trip.act(Reset)?;
    }
    for help in [true, false] {
        let hud = hud::draw(&trip, help, None)?;
        assert!((3..110_000).contains(&hud.count()) && hud.count().is_multiple_of(3));
        assert!(
            hud.data
                .as_chunks::<4>()
                .0
                .iter()
                .all(|&v| f32::from_le_bytes(v).is_finite())
        );
    }
    trip.steps.resize(LIMIT, Next);
    assert!(trip.act(Shutter).is_err());
    Ok(())
}
