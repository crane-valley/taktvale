use super::*;
use crate::session::Source;
use serde_json::{Value, json};
use taktvale_action::crossing::{CEDAR, Host};

fn read(value: &Value, mission: &Mission) -> Result<Acting> {
    Acting::read(&serde_json::to_vec(value)?, mission)
}

#[test]
fn delivery_protects_the_hands_and_fades_in_at_rest() -> Result<()> {
    let src = Source::Plan(Box::new(Mission::read(CEDAR.as_bytes())?));
    let scene = Scene::read(include_bytes!("../../cedar.json"))?;
    let acting = read(
        &json!({"version":1,"cues":[
            {"seat":1,"start":36,"end":144,"look":"camera","face":"joy","gesture":"wave"}
        ]}),
        src.mission(),
    )?;
    for tick in [36, 58, 87, 120, 144] {
        let game = Session::open(&src, tick, false, Host::Offline)?;
        let poses = acting.sample(&game, &scene);
        assert!(poses[1..].iter().all(Option::is_none));
        match tick {
            36 | 144 => assert_eq!(poses[0], None),
            58 => {
                let pose = poses[0].unwrap();
                assert_eq!(pose.gesture, Gesture::None);
                assert_eq!(pose.yaw, game.workers[0].yaw);
                assert_eq!(pose.reach, 0.);
            }
            87 => assert_eq!(poses[0].unwrap().reach, 0.),
            120 => assert_eq!(poses[0].unwrap().reach, 1.),
            _ => unreachable!(),
        }
    }
    Ok(())
}

#[test]
fn reject_invalid_or_overlapping_instructions() -> Result<()> {
    let guide = Mission::read(CEDAR.as_bytes())?;
    let one = json!({"seat":1,"start":0,"end":10,"look":"fox"});
    let sheet = |cue: &Value| json!({"version":1,"cues":[cue]});
    assert!(read(&sheet(&one), &guide).is_ok());
    let mut pairs = json!({"version":1,"cues":[
        {"seat":1,"start":10,"end":14,"face":"smile"},one
    ]});
    assert!(read(&pairs, &guide).is_err());
    pairs["cues"][0]["start"] = json!(11);
    assert!(read(&pairs, &guide).is_ok());
    for (k, v) in [
        ("seat", json!(0)),
        ("seat", json!(5)),
        ("seat", json!(1.5)),
        ("start", json!(11)),
        ("start", json!(-1)),
        ("end", json!(guide.ticks() + 1)),
        ("fade", json!(6)),
        ("fade", json!(null)),
        ("look", json!("seat1")),
        ("look", json!(null)),
        ("look", json!({"fox":null})),
        ("face", json!("laugh")),
        ("gesture", json!("turn")),
        ("bad", json!(true)),
    ] {
        let mut cue = one.clone();
        cue[k] = v;
        assert!(read(&sheet(&cue), &guide).is_err(), "{cue}");
    }
    for invalid in [
        json!([1, []]),
        json!({"version":2,"cues":[]}),
        json!({"version":1,"cues":[],"other":2}),
        sheet(&json!({"seat":1,"start":9,"end":9,"face":"neutral","gesture":"none"})),
        sheet(&json!([1, 0, 10, 0, "camera", "joy", "wave"])),
    ] {
        assert!(read(&invalid, &guide).is_err(), "{invalid}");
    }
    assert!(Acting::read(&vec![b' '; MAX_BYTES + 1], &guide).is_err());
    assert!(
        Acting::read(
            br#"{"version":1,"cues":[{"seat":1,"seat":2,"start":1,"end":4,"look":"fox"}]}"#,
            &guide
        )
        .is_err()
    );
    let mut many = json!({"version":1,"cues":(0..=MAX_CUES).map(|i|json!({
        "start":i,"end":i,"seat":2,"face":"joy"
    })).collect::<Vec<_>>()});
    assert!(read(&many, &guide).is_err());
    many["cues"].as_array_mut().unwrap().pop();
    assert!(read(&many, &guide).is_ok());
    for target in ["hearth", "depot"] {
        let mut cue = one.clone();
        cue["look"] = json!(target);
        let plain = Mission::read(crate::SAMPLE.as_bytes())?;
        assert!(read(&sheet(&cue), &plain).is_err());
    }
    Ok(())
}

#[test]
fn timeline_seeks_match_forward_play_and_use_the_current_lens() -> Result<()> {
    let src = Source::Plan(Box::new(Mission::read(CEDAR.as_bytes())?));
    let mut scene = Scene::read(include_bytes!("../../cedar.json"))?;
    let acting = read(
        &json!({"version":1,"cues":[
            {"seat":1,"start":0,"end":134,"fade":0,"look":"camera","face":"smile","gesture":"wave"},
            {"seat":2,"start":118,"end":126,"face":"worry","look":"seat1"},
            {"seat":3,"start":121,"end":121,"look":"depot"},
            {"seat":4,"start":110,"end":120,"fade":1,"look":"fox","gesture":"cheer"}
        ]}),
        src.mission(),
    )?;
    let mut game = Session::open(&src, 0, false, Host::Offline)?;
    let mut worked = false;
    for tick in 0..=135 {
        if tick > 0 {
            game.step(None)?;
        }
        let poses = acting.sample(&game, &scene);
        if matches!(tick, 0 | 15 | 47 | 82 | 120 | 121 | 135) {
            let at = Session::open(&src, tick, false, Host::Offline)?;
            assert_eq!(poses, acting.sample(&at, &scene));
        }
        if game.workers[0].work(tick).0 > 0. {
            worked = true;
            assert_eq!(poses[0].unwrap().gesture, Gesture::None);
        }
        if tick == 120 {
            assert_eq!(poses[1].unwrap().weight, 0.5);
            let mut reverse = scene;
            reverse.camera.azimuth = if scene.camera.azimuth > 0. {
                scene.camera.azimuth - 180.
            } else {
                scene.camera.azimuth + 180.
            };
            let moved = acting.sample(&game, &reverse);
            assert_ne!(poses[0].unwrap().yaw, moved[0].unwrap().yaw);
            assert_eq!(poses[1..], moved[1..]);
            scene = reverse;
        }
        if tick == 121 {
            assert_eq!(poses[2].unwrap().weight, 1.);
        }
        if tick == 135 {
            assert!(poses.iter().all(Option::is_none));
        }
        for p in poses.into_iter().flatten() {
            assert!(p.turn.abs() <= 0.86 && (-0.36..=0.48).contains(&p.pitch));
            assert!((0.0..=1.0).contains(&p.reach));
        }
    }
    assert!(worked);
    Ok(())
}
