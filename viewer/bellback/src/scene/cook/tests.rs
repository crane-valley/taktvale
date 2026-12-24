use super::*;
use crate::{Source, Take, take::Event};
use taktvale_bellback::landmarks::Landmark;

mod timing;

const DUSK: &[u8] = include_bytes!("../../../examples/dusk.json");
const TRAIL: &[u8] = include_bytes!("../../../examples/trail.json");
const GUARDIAN: &[u8] = include_bytes!("../../../examples/guardian.json");
const FIGHTERS: &[u8] = include_bytes!("../../../examples/fighters.json");
const MILL: &[u8] = include_bytes!("../../../examples/low-tide/scene.json");
const SCENES: [&[u8]; 10] = [
    DUSK,
    TRAIL,
    GUARDIAN,
    FIGHTERS,
    MILL,
    include_bytes!("../../../examples/knockdown/scene.json"),
    include_bytes!("../../../examples/cinder-bend/scene.json"),
    include_bytes!("../../../examples/kiln-tide.json"),
    include_bytes!("../../../examples/last-bell.json"),
    include_bytes!("../../../examples/reedglass.json"),
];

const FIXTURE: &[u8] = br#"{
  "format":1,"expedition":true,"seat":3,"size":[3840,2160],"fps":240,
  "samples":4,"shadow_size":2048,"indicators":true,"leaves":512,"sparks":128,
  "pickup":{"approach_m":2.5,"crouch_m":0.125,"lift_ticks":19,"stow_ticks":27},
  "guardian_motion":{"sweep":[{"phase":"windup","percent":50,"lift_percent":-98,"turn_deg":-30}],
    "crash":[{"phase":"active","percent":60,"bell_deg":20}],
    "ripple":[{"phase":"recovery","percent":75,"jaw_deg":-24,"pitch_deg":18}]},
  "fighter_motion":{"attack_percent":82,"reaction_percent":99},
  "impact":{"hitstop_ticks":2,"mantle_percent":3,"plume_percent":4,"dust_percent":5},
  "dynamics":{"impulse_percent":200,"wind_percent":9},
  "camera":{"focus":"pair","azimuth":-0.0,"elevation":2,"distance":3,"height":4,"fov":51},
  "lighting":{"toward_sun":[-0.25,0.5,1],"sunlight":[1,2,3],"sky":[4,3,2],
    "ground":[0.1,0.2,0.3],"mist":[1,0,1],"density":0.003},
  "landmarks":[{"id":"wind","land_seed":4294967295,"at":[-2147483648,2147483647],
    "form":"windmill","paint":"ochre","yaw_degrees":-360,
    "signal":{"on":"freeze","delay_ticks":3600,"rise_ticks":600}}],
  "shots":[
    {"id":"sail","event":"departure","shift":-3600,"camera":{"focus":{"landmark":"wind"},
      "azimuth":180,"elevation":21,"distance":9,"height":2,"fov":61}},
    {"id":"hit","event":{"guardian":{"slot":0,"kind":"ripple","when":"hit"}},"shift":3600,
     "camera":{"focus":"event","azimuth":-120,"elevation":9,"distance":12,"height":4,"fov":44}}
  ]
}"#;

#[test]
fn stable_layout_includes_all_optional_records_and_their_tags() -> Result<()> {
    let data = cook(FIXTURE)?;
    assert_eq!(data.len(), 236);
    assert_eq!(
        identity(&data),
        "aefd5eb0c1985fd785c1d18748ad5f97f2941d4b1dbe719a0e7c87c45eb7273f"
    );
    let restored = wire::decode(&data)?;
    assert_eq!(restored.camera.azimuth.to_bits(), (-0.0f32).to_bits());
    assert_eq!(cook(&restored.export()?)?, data);
    // Track count and phase, landmark tags and binding, then guardian event fields.
    for (offset, bad) in [
        (116, 17),
        (117, 3),
        (140, 101),
        (166, 2),
        (167, 4),
        (170, 8),
        (184, 6),
        (210, 255),
        (211, 3),
        (212, 3),
    ] {
        let mut invalid = data.clone();
        invalid[offset] = bad;
        assert!(wire::decode(&invalid).is_err(), "offset {offset}");
    }
    Ok(())
}

#[test]
fn examples_round_trip_through_editable_text_and_detect_stale_files() -> Result<()> {
    for source in SCENES {
        let data = cook(source)?;
        let id = identity(&data);
        let scene = open(&data, &id)?;
        assert!(data.len() < source.len());
        assert_eq!(json!(scene), json!(Scene::read(source)?));
        assert_eq!(cook(&scene.export()?)?, data);
        assert_eq!(wire::encode(&in_game(&data)?)?, data);
        assert_eq!(wire::encode(&in_game(source)?)?, data);
        assert!(open(source, &identity(source)).is_err());
        assert!(open(&data, &id.to_uppercase()).is_err());
        let mut other = data.clone();
        other[8] ^= 2;
        assert!(open(&other, &id).is_err());
        assert!(open(&other, &identity(&other)).is_ok());
        for len in 0..data.len() {
            assert!(wire::decode(&data[..len]).is_err(), "length {len}");
        }
        other.push(0);
        assert!(wire::decode(&other).is_err());
    }
    Ok(())
}

#[test]
fn reject_invalid_fields_even_with_a_new_identity() -> Result<()> {
    let mut scene = Scene::read(DUSK)?;
    scene.impact = None;
    scene.dynamics = None;
    scene.fighter_motion = None;
    scene.guardian_motion = None;
    scene.shots.truncate(1);
    scene.shots[0].id = "a".into();
    scene.shots[0].event = Event::Entry;
    scene.camera.azimuth = -0.;
    let data = wire::encode(&scene)?;
    // Header through lighting is 106 bytes. No optional rows precede the shot.
    assert_eq!(&data[..9], b"TVVIEW01\0");
    assert_eq!(&data[22..26], &(-0.0f32).to_le_bytes());
    assert_eq!(&data[106..111], &[0, 1, 1, b'a', 9]);
    assert_eq!(wire::encode(&wire::decode(&data)?)?, data);
    for (offset, value) in [
        (7, b'2'),
        (8, 128),
        (13, 0),
        (14, 3),
        (17, 4),
        (20, 129),
        (21, 4),
        (21, 5),
        (106, 17),
        (107, 0),
        (107, 17),
        (108, 29),
        (109, b'/'),
        (109, 255),
        (110, 255),
        (112, 60),
        (113, 5),
    ] {
        let mut invalid = data.clone();
        invalid[offset] = value;
        assert!(
            open(&invalid, &identity(&invalid)).is_err(),
            "offset {offset}"
        );
    }
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for offset in (22..106).step_by(4) {
            let mut invalid = data.clone();
            invalid[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(wire::decode(&invalid).is_err());
        }
    }
    assert!(wire::decode(&[0; wire::LIMIT + 1]).is_err());
    Ok(())
}

#[test]
fn optional_blocks_and_bindings_share_the_source_constraints() -> Result<()> {
    let reject = |scene: &Scene| -> Result<()> {
        let data = wire::encode(scene)?;
        assert!(open(&data, &identity(&data)).is_err());
        Ok(())
    };
    let mut s = Scene::read(GUARDIAN)?;
    let score = s.guardian_motion.as_mut().unwrap();
    let keys = &mut score.sweep;
    keys[0].turn_deg = 31;
    reject(&s)?;
    let mut s = Scene::read(MILL)?;
    s.landmarks.push(s.landmarks[0].clone());
    reject(&s)?;
    s.landmarks.pop();
    s.landmarks[0].yaw_degrees = -361;
    reject(&s)?;
    let mut s = Scene::read(TRAIL)?;
    s.pickup.as_mut().unwrap().lift_ticks = 0;
    reject(&s)?;
    let mut s = Scene::read(DUSK)?;
    s.dynamics.as_mut().unwrap().impulse_percent = 201;
    reject(&s)?;
    s.dynamics = None;
    s.impact.as_mut().unwrap().plume_percent = 101;
    reject(&s)?;
    s.impact = None;
    s.shots[0].id = s.shots[1].id.clone();
    reject(&s)?;
    Ok(())
}

#[test]
fn scene_selection_preserves_shot_times_subjects_and_replay() -> Result<()> {
    let sample = Take::load(&Source::Sample)?;
    let bytes = taktvale_expedition::cook(&sample.recording).map_err(anyhow::Error::msg)?;
    let id = identity(&bytes);
    for source in [DUSK, TRAIL, GUARDIAN, FIGHTERS] {
        let scene = Scene::read(source)?;
        let view = wire::decode(&cook(source)?)?;
        let take = Take::from_product(&bytes, &id, scene.expedition)?;
        Landmark::check_map(&view.landmarks, &take.local().mission)?;
        assert_eq!(take.local().trace, sample.local().trace);
        for (shot, other) in scene.shots.iter().zip(&view.shots) {
            assert_eq!(shot.resolve(&take.marks), other.resolve(&take.marks));
            let a = shot.view(&take.marks);
            let b = other.view(&take.marks);
            assert_eq!(json!([a, a.subject]), json!([b, b.subject]));
        }
    }
    Ok(())
}
