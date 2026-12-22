use super::*;
use crate::{
    Book, Mode, Playback, Scene, Session, Source, Take, Weather, clip::Plan, scene, take::Event,
};
use serde_json::json;
use taktvale_action::frontier::{Journal, Mission, SAMPLE};

const SCENE: &[u8] = include_bytes!("../../examples/guardian.json");
const SWEEP: &[u8] = include_bytes!("../../examples/sweep.json");
const SLAM: &[u8] = include_bytes!("../../examples/slam.json");

#[test]
fn sample_moves_follow_the_recorded_first_active_input() -> Result<()> {
    let game = Session {
        scene: Scene::read(SCENE)?,
        take: Take::load(&Source::Sample)?,
        weather: Weather::default(),
        book: Book::new()?,
    };
    assert_eq!(game.take.marks.at(Event::Ripple), None);
    let mut playback = Playback::new(&game.take)?;
    for (request, at, count, attack) in [
        (SWEEP, 1020, 76, Pattern::Sweep),
        (SLAM, 1230, 52, Pattern::Crash),
    ] {
        let plan = Plan::compile(&game.take, &game.scene, game.weather, request)?;
        let anchor = plan.report["anchor_index"].as_u64().unwrap() as usize;
        assert_eq!(plan.views.len(), count);
        assert_eq!(plan.views[anchor].0, at);
        for (i, &(t, _)) in plan.views.iter().enumerate() {
            playback.seek(&game.take, t)?;
            let motion = game
                .scene
                .guardian_motion
                .as_ref()
                .unwrap()
                .sample(playback.trip.game(), 0);
            let frame = &plan.report["frames"][i];
            assert_eq!(frame["guardian_motion"], json!(motion));
            assert_eq!(frame["trace"], playback.trip.game().trace());
            assert_eq!(frame["state"], playback.trip.game().digest());
            if i == anchor {
                let sample = motion.unwrap();
                assert_eq!(
                    (sample.pattern, sample.phase, sample.phase_tick),
                    (attack, Phase::Active, 0)
                );
                assert!(
                    playback
                        .checks
                        .iter()
                        .any(|c| c.candidate.attacker == 4 && c.candidate.sample == 0)
                );
            }
        }
    }
    Ok(())
}

#[test]
fn authored_pose_changes_joints_and_preserves_contact_geometry() -> Result<()> {
    let mut game = Session {
        scene: Scene::read(SCENE)?,
        take: Take::load(&Source::Sample)?,
        weather: Weather::default(),
        book: Book::new()?,
    };
    let mut play = Playback::new(&game.take)?;
    let (t, camera) = game.camera("sweep")?;
    play.seek(&game.take, t)?;
    let altered = game.prepare(&play, camera, [640, 360])?;
    let zones = game.build(&play, camera, [640, 360], Mode::Contact, true)?;
    let report = game.describe(&play, &altered);
    assert_eq!(report["guardian_motion"]["offset"]["turn_deg"], 14.);
    let motion = game.scene.guardian_motion.take();
    let neutral = game.prepare(&play, camera, [640, 360])?;
    let base = game.describe(&play, &neutral);
    for k in ["events", "checks", "state", "trace", "camera", "wind"] {
        assert_eq!(report[k], base[k], "{k}");
    }
    assert!(base.get("guardian_motion").is_none());
    assert_ne!(altered.batch.poses, neutral.batch.poses);
    let plain = game.build(&play, camera, [640, 360], Mode::Contact, true)?;
    assert_eq!(zones.models.data, plain.models.data);
    assert_eq!(zones.batch.poses, plain.batch.poses);
    game.scene.guardian_motion = motion;
    play.seek(&game.take, 1258)?;
    assert!(game.prepare(&play, camera, [640, 360])?.motion.is_none());
    play.seek(&game.take, t)?;
    assert_eq!(
        altered.batch.poses,
        game.prepare(&play, camera, [640, 360])?.batch.poses
    );
    Ok(())
}

fn record(mission: Mission, end: u32) -> Result<Take> {
    let mut log = Journal::new(mission).map_err(anyhow::Error::msg)?;
    for _ in 0..end {
        log.step(log.game().scripted())
            .map_err(anyhow::Error::msg)?;
    }
    Take::index(log.save())
}

#[test]
fn retimed_actions_move_shots_and_a_short_recording_cannot_predict_an_attack() -> Result<()> {
    let mut mission = Mission::read(SAMPLE.as_bytes()).map_err(anyhow::Error::msg)?;
    let full = record(mission.clone(), 1700)?;
    let scene = Scene::read(SCENE)?;
    let ripple = full.marks.at(Event::Ripple).unwrap();
    let mut play = Playback::new(&full)?;
    play.seek(&full, ripple)?;
    let wave = scene
        .guardian_motion
        .as_ref()
        .unwrap()
        .sample(play.trip.game(), 0)
        .unwrap();
    assert_eq!(
        (wave.pattern, wave.phase, wave.phase_tick),
        (Pattern::Ripple, Phase::Active, 0)
    );
    mission.boss.moves[0].windup += 17;
    let early = record(mission.clone(), 1036)?;
    assert_eq!(early.marks.at(Event::Sweep), None);
    assert!(Plan::compile(&early, &scene, Weather::default(), SWEEP).is_err());
    let shifted = record(mission, 1150)?;
    let plan = Plan::compile(&shifted, &scene, Weather::default(), SWEEP)?;
    assert_eq!(plan.report["anchor_boundary"], 1037);
    assert_eq!(
        plan.report["frames"][35]["guardian_motion"]["offset"]["turn_deg"],
        14.
    );
    Ok(())
}

#[test]
fn exact_phase_ends_and_smallest_intervals_stay_in_range() -> Result<()> {
    let scene = Scene::read(SCENE)?;
    let score = scene.guardian_motion.unwrap();
    let mut action = Mission::read(SAMPLE.as_bytes())
        .map_err(anyhow::Error::msg)?
        .boss
        .moves[0];
    for (windup, active, recovery) in [(1, 2, 1), (600, 120, 600)] {
        action.windup = windup;
        action.active = active;
        action.recovery = recovery;
        for age in 0..action.duration() {
            let sample = score.pose(action, 1, age).unwrap();
            assert!(sample.phase_tick < sample.phase_ticks);
            assert!(sample.offset.turn_deg.abs() <= 30.);
        }
        assert_eq!(
            score.pose(action, 0, 0).unwrap().offset,
            GuardianPose::default()
        );
        assert_eq!(
            score
                .pose(action, 0, u32::from(windup))
                .unwrap()
                .offset
                .turn_deg,
            14.
        );
        assert!(score.pose(action, 0, action.duration()).is_none());
    }
    Ok(())
}

#[test]
fn reject_unknown_channels_extreme_angles_and_ambiguous_phase_joins() -> Result<()> {
    let mut scene = json!(Scene::read(scene::DEFAULT.as_bytes())?);
    let key = json!({"phase":"windup","percent":100,"turn_deg":1});
    for bad in [
        json!({}),
        json!({"crash": [key,key]}),
        json!({"sweep":[key,{"phase":"active","percent":0}]}),
        json!({"sweep":[key,{"phase":"windup","percent":81}]}),
        json!({"ripple":[{"phase":"windup","percent":0}]}),
        json!({"ripple":[{"phase":"recovery","percent":100}]}),
        json!({"crash":[{"phase":"active","percent":101}]}),
        json!({"crash":[{"phase":"active","percent":22,"jaw_deg":-32768}]}),
        json!({"crash":[{"phase":"active","percent":22,"lift_percent":101}]}),
        json!({"crash":[{"phase":"active","percent":22,"damage":100}]}),
        json!({"sweep":(1..=17).map(|n| json!({"phase":"windup","percent":n})).collect::<Vec<_>>()}),
    ] {
        scene["guardian_motion"] = bad;
        assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    }
    Ok(())
}
