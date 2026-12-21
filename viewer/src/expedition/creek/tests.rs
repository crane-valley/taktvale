use super::{
    ground::{Ground, centre},
    scene::{Scene, vec3},
    trail,
};
#[cfg(not(fir_creek_standalone))]
use crate::gpu::woodland;
use crate::math::{V, X, Y, Z};
#[cfg(not(fir_creek_standalone))]
use wgpu::naga;
#[test]
fn validate_forest_shader_and_effects_offline() {
    #[cfg(not(fir_creek_standalone))]
    {
        let module = naga::front::wgsl::parse_str(woodland::SOURCE).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
    }
    let recipe = include_str!("../../../effects/fir-creek.json");
    let effects = crate::particles::Recipe::read(recipe.as_bytes()).unwrap();
    assert_eq!(effects.text(), recipe.replace("\r\n", "\n"));
}
#[test]
fn editable_snapshot_round_trips_and_rejects_invalid_replacements() {
    let reference = Scene::read(None).unwrap();
    let raw = reference.text().unwrap();
    assert_eq!(raw, super::scene::DEFAULT.replace("\r\n", "\n"));
    let s = Scene::decode(raw.as_bytes()).unwrap();
    assert_eq!(s.text().unwrap(), raw);
    let key = "/sky/haze";
    let old = s.sky.haze;
    let next = s.edit(key, "0.019").unwrap();
    assert_eq!(s.changes(&next).unwrap()[0]["path"], key);
    assert_eq!(
        next.edit(key, &old.to_string()).unwrap().text().unwrap(),
        raw
    );
    for (k, v) in [
        (key, "1"),
        (key, "null"),
        ("/sky/unknown", "1"),
        ("/camp", "{}"),
        ("/cameras/camp/eye", "[0,0,0]"),
        ("/creek/width", "-1"),
        ("/landmarks/roots/model", r#""../../entry""#),
        ("/walk/1/tick", "0"),
        ("/walk", "[]"),
        ("/walk/0/aim", "[2.4,1.4,12]"),
    ] {
        assert!(s.edit(k, v).is_err(), "{k}");
    }
    assert!(Scene::decode(&vec![0; 65537]).is_err());
    for name in ["walk", "aux", "../outside", "con", "a.b", "com1"] {
        let mut invalid = s.clone();
        invalid.cameras.insert(name.into(), s.cameras["camp"]);
        assert!(invalid.validate().is_err());
    }
}
#[test]
fn path_lies_above_the_land_and_water_and_hits_the_authored_stops() {
    let s = Scene::read(None).unwrap();
    let g = Ground::new(&s);
    assert!(g.height(centre(1.), 1.) < 0.);
    assert!(g.height(s.camp.position[0], s.camp.position[1]) > 0.4);
    for k in &s.walk {
        let sample = trail::route(&s, g, k.tick);
        let [x, z] = k.position;
        assert!((vec3(sample.aim) - vec3(k.aim)).length() < 0.00001);
        assert!((vec3(sample.eye) - g.point(x, z) - Y * k.height).length() < 0.00001);
    }
    let mut last = trail::route(&s, g, 0);
    for tick in 1..=s.end() {
        let sample = trail::route(&s, g, tick);
        let [x, y, z] = sample.eye;
        assert!(y > g.height(x, z).max(0.) + 0.5);
        assert!((vec3(last.eye) - vec3(sample.eye)).length() < 0.07);
        assert!(
            sample
                .lens(1.)
                .unwrap()
                .forward
                .dot(last.lens(1.).unwrap().forward)
                > 0.998
        );
        last = sample;
    }
}
#[test]
fn walking_slides_around_solids_and_stays_inside_the_grove() {
    let p = trail::slide(&[(V::default(), 0.3)], X * 0.525 + Y, -X * 0.05 + Z * 0.04);
    assert!(p.0.hypot(p.2) >= 0.513 && p.2 > 0.);
    assert_eq!(p.1, 1.);
    assert_eq!(trail::slide(&[], V(16., 0., -16.), X - Z), V(16., 0., -16.));
}
#[test]
fn named_camera_and_landmark_edits_validate_the_whole_scene() {
    let scene = Scene::read(None).unwrap();
    let pose = r#"{"eye":[2,1,2],"aim":[1,1,1],"focal":2.3,"aperture_mm":21}"#;
    let lens = scene.edit("/cameras/sprig", pose).unwrap();
    assert_eq!(lens.cameras["sprig"].focus(), [2f32.sqrt(), 21.]);
    assert!(lens.edit("/cameras/sprig/aperture_mm", "101").is_err());
    assert!(lens.edit("/cameras/aux", pose).is_err());
    assert!(lens.edit("/cameras/other", "[]").is_err());
    let root = serde_json::to_string(&scene.landmarks["roots"]).unwrap();
    let another = lens.edit("/landmarks/fir-roots", &root).unwrap();
    assert_eq!(another.landmarks.len(), scene.landmarks.len() + 1);
    let original = scene.text().unwrap();
    for (key, member) in [("cameras", pose), ("landmarks", root.as_str())] {
        let start = format!("\"{key}\": {{");
        let duplicate = original.replace(&start, &format!("{start}\"a\":{member},\"a\":{member},"));
        assert!(Scene::decode(duplicate.as_bytes()).is_err());
    }
}
#[test]
fn probing_a_waterway_and_ground_uses_the_same_elevation_as_the_walk() {
    let s = Scene::read(None).unwrap();
    let at = trail::probe(&s, centre(0.), 0.).unwrap();
    assert!(at["water_depth"].as_f64().unwrap() > 0.);
    assert_eq!(at["standing_eye"][1], serde_json::json!(1.61f32));
    let g = Ground::new(&s);
    let at = trail::probe(&s, 4., -3.).unwrap();
    assert_eq!(at["point"], serde_json::json!(g.point(4., -3.).array()));
    for value in [f32::NAN, f32::INFINITY, 41.] {
        assert!(trail::probe(&s, value, 0.).is_err());
    }
}
#[test]
fn crouching_respects_height_above_the_bank_and_the_water() {
    let scene = Scene::read(None).unwrap();
    let g = Ground::new(&scene);
    for (x, z) in [(centre(1.), 1.), (8., 8.), (16., 16.)] {
        let floor = g.height(x, z).max(0.);
        let mut p = V(x, 0.14, z);
        for (crouch, head) in [(true, 0.66), (false, 1.61), (true, 0.66)] {
            for _ in 0..120 {
                p = trail::follow(g, p, crouch);
                assert!(p.1 >= floor + 0.22);
            }
            assert!((p.1 - floor - head).abs() < 0.0001);
        }
    }
}
