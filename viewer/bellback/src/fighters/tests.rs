use super::*;
use crate::{
    Session, Source,
    scene::Scene,
    take::{Playback, Take},
};
use taktvale_action::{frontier::Button, hunt::Decision};
use taktvale_bellback::{battle::kinetics::Style, math::metres};

const STAGE: &[u8] = include_bytes!("../../examples/fighters.json");

fn session() -> Result<Session> {
    Ok(Session {
        scene: Scene::read(STAGE)?,
        weather: Weather::default(),
        take: Take::load(&Source::Sample)?,
        book: Book::new()?,
    })
}

fn point(value: &Value) -> V {
    let [x, y, z]: [f32; 3] = serde_json::from_value(value.clone()).unwrap();
    V(x, y, z)
}

#[test]
fn action_cameras_track_the_recorded_seat_through_handles_and_alternate_inputs() -> Result<()> {
    let game = session()?;
    for (request, boundary, slot) in [
        (
            include_bytes!("../../examples/attack.json").as_slice(),
            964,
            0,
        ),
        (
            include_bytes!("../../examples/recoil.json").as_slice(),
            1020,
            3,
        ),
    ] {
        let plan = clip::Plan::compile(&game.take, &game.scene, game.weather, request)?;
        assert_eq!(
            plan.report["subject"],
            json!({"slot":slot,"boundary":boundary})
        );
        let mut play = Playback::new(&game.take)?;
        for index in [
            0,
            plan.views.len() - 1,
            plan.report["anchor_index"].as_u64().unwrap() as usize,
        ] {
            let (t, camera) = plan.views[index];
            play.seek(&game.take, t)?;
            let image = game.prepare(&play, camera, game.scene.size)?;
            assert_eq!(image.seat, slot);
            assert_eq!(game.describe(&play, &image)["fighter_pose"]["slot"], slot);
            assert!(camera.controlled().subject.is_none());
        }
    }
    let mut play = Playback::new(&game.take)?;
    play.seek(&game.take, 901)?;
    let mut command = [taktvale_action::frontier::Input::default(); 4];
    command[2].button = Button::Heavy;
    command[3].button = Button::Light;
    play.advance(command)?;
    let shifted = Take::index(play.trip.save())?;
    let view = game.scene.shots[0].view(&shifted.marks);
    let subject = view.subject.unwrap();
    assert_eq!((subject.slot, subject.boundary), (2, 902));
    assert!(game.scene.shots[0].resolve(&shifted.marks).is_none());
    assert!(game.scene.shots[1].view(&shifted.marks).subject.is_none());
    Ok(())
}

#[test]
fn authored_body_follows_the_tip_and_eases_into_the_first_active_sample() -> Result<()> {
    let game = session()?;
    let mut play = Playback::new(&game.take)?;
    let mut counts = [0; 2];
    let mut last = None;
    for t in 936..=1100 {
        play.seek(&game.take, t)?;
        let h = play.trip.game().hunt();
        let tick = h.state().tick - 1;
        let pose = play.models.compose(h, 0, Mode::Colour, false);
        for (i, m) in h.state().members.iter().enumerate() {
            let fighter = describe(&pose.draws, i).unwrap();
            let tip = point(&fighter["blade_tip_m"]);
            if let Some(path) = h.blade(m, tick) {
                let target = metres(path.volume.at, [0; 3]);
                assert!((target - tip).length() < 0.00001, "tip at {t}:{i}");
                counts[usize::from(m.swing.unwrap().heavy)] += 1;
                if t == 964 && i == 0 {
                    assert!((tip - last.unwrap()).length() < 0.10);
                }
            }
            if i == 0 {
                last = Some(tip)
            }
        }
    }
    assert!(counts[0] > 0 && counts[1] > 0);
    Ok(())
}

#[test]
fn only_confirmed_hits_move_the_upper_body_and_the_feet_stay_planted() -> Result<()> {
    let mut game = session()?;
    let mut play = Playback::new(&game.take)?;
    let (_, cam) = game.camera("recoil")?;
    let mut peak = None;
    for t in [1019, 1020, 1024, 1030, 1039, 1024] {
        play.seek(&game.take, t)?;
        game.scene.fighter_motion = Some(Style::default());
        let full = game.prepare(&play, cam, game.scene.size)?;
        let a = describe(&full.models.draws, 3).unwrap();
        game.scene.fighter_motion.as_mut().unwrap().reaction_percent = 0;
        let still = game.prepare(&play, cam, game.scene.size)?;
        let b = describe(&still.models.draws, 3).unwrap();
        assert_eq!(a["boots_m"], b["boots_m"]);
        if t == 1019 || t == 1039 {
            assert_eq!(a, b)
        }
        if t == 1024 {
            assert!((point(&a["head_m"]) - point(&b["head_m"])).length() > 0.24);
            assert_eq!(peak.get_or_insert(a.clone()), &a);
        }
        assert_eq!(full.wind.data, still.wind.data);
    }
    let evade = branch::Orders::read(&game.take, 3, include_bytes!("../../examples/evade.json"))?;
    play.seek(&game.take, 954)?;
    for t in 954..1024 {
        let mut input = game.take.tape.at(t).map_err(anyhow::Error::msg)?;
        input[3] = evade.input(t).unwrap();
        play.advance(input)?;
        if t == 1016 {
            assert!(play.events.as_ref().unwrap().dodges.contains(&3));
        }
        if t == 1019 {
            assert!(
                play.checks
                    .iter()
                    .any(|c| c.candidate.target == 3 && c.result == Decision::Dodged)
            );
        }
    }
    let neutral = game.prepare(&play, cam, game.scene.size)?;
    game.scene.fighter_motion = Some(Style::default());
    let guarded = game.prepare(&play, cam, game.scene.size)?;
    assert_eq!(
        describe(&neutral.models.draws, 3),
        describe(&guarded.models.draws, 3)
    );
    Ok(())
}

#[test]
fn reject_invalid_weight_and_camera_combinations() -> Result<()> {
    let mut scene: Value = serde_json::from_slice(STAGE)?;
    for style in [
        json!({"attack_percent":101,"reaction_percent":40}),
        json!({"attack_percent":100,"reaction_percent":-1}),
        json!({"attack_percent":0,"reaction_percent":0,"hold":1}),
        json!({"attack_percent":37.2}),
    ] {
        scene["fighter_motion"] = style;
        assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    }
    scene["fighter_motion"] = json!({"attack_percent":0,"reaction_percent":0});
    Scene::read(&serde_json::to_vec(&scene)?)?;
    scene["shots"][0]["event"] = json!("sweep");
    assert!(Scene::read(&serde_json::to_vec(&scene)?).is_err());
    Ok(())
}
