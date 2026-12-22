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
            965,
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

// Project the submitted vertices onto the boss's forward axis for this
// fixed +Z approach. Disjoint intervals also separate the triangles.
// The movement rig itself never reads presentation data.
fn depth_range(book: &Book, image: &crate::Image, name: &str) -> (f32, f32) {
    let i = image
        .models
        .draws
        .iter()
        .position(|d| d.name() == name)
        .unwrap();
    let draw = &image.models.draws[i];
    let stride = image.batch.poses.len() / image.models.draws.len();
    let joint = &image.batch.poses[i * stride..][..stride];
    let word = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let first = word(joint) as usize * 4;
    let count = word(&joint[8..]) as usize;
    // The bend vector follows the index range, origin and three basis columns.
    let bend = f32::from_bits(word(&joint[5 * 16 + 8..]));
    let mut range = (f32::INFINITY, f32::NEG_INFINITY);
    for address in book.bytes[first..first + 4 * count].as_chunks::<4>().0 {
        let point = &book.bytes[word(address) as usize * 4..][..16];
        let v = |n: usize| f32::from(i16::from_le_bytes([point[n], point[n + 1]])) / 8192.;
        let z = draw.point(V(v(0), v(2), v(4))).2 + bend * f32::from(point[11]) / 255.;
        range = (range.0.min(z), range.1.max(z));
    }
    assert!(range.0 <= range.1);
    range
}

#[test]
fn the_front_traveler_stays_clear_of_the_rendered_face() -> Result<()> {
    let mut game = session()?;
    game.scene = Scene::read(include_bytes!("../../examples/guardian.json"))?;
    let authored = game.scene.guardian_motion.take();
    assert!(authored.is_some());
    for motion in [None, authored] {
        game.scene.guardian_motion = motion;
        let mut play = Playback::new(&game.take)?;
        let mut worst = (f32::INFINITY, 0);
        for t in (1046..=1101).chain(1245..=1257) {
            play.seek(&game.take, t)?;
            let boss = play.trip.game().hunt().state().boss;
            assert_eq!(boss.aim, [0, 4096]);
            let image = game.prepare(&play, game.scene.camera, game.scene.size)?;
            let part = |id| depth_range(&game.book, &image, id);
            let front = part("visor").1.max(part("jaw").1);
            let back = part("mask").0.min(part("hat").0);
            let gap = back - front;
            if gap < worst.0 {
                worst = (gap, t);
            }
        }
        eprintln!(
            "authored = {}, minimum gap in metres and boundary = {worst:?}",
            game.scene.guardian_motion.is_some()
        );
        assert!(worst.0 > 0.01, "expected a clear gap at {worst:?}");
    }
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
        let mut input = game.take.local().at(t).map_err(anyhow::Error::msg)?;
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
