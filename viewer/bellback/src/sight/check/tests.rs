use super::*;
use crate::{Take, Weather};
use std::fs;
use taktvale_action::frontier::{
    campaign::{Progress, outline},
    crew::Recording,
};

const SCENE: &[u8] = include_bytes!("../../../examples/kiln-tide.json");
const REQUEST: &[u8] = include_bytes!("../../../examples/kiln-sight.json");
const ROUTE: &[u8] = include_bytes!("../../../../../action/examples/kiln-tide.json");

fn recording() -> Recording {
    let book = outline::compose(ROUTE).unwrap();
    let mut run = Progress::new(&book).rehearse("kiln").unwrap();
    Recording::Placed(run.legs.pop().unwrap().save)
}

fn setup(save: &Recording, scene: Scene) -> Result<Session> {
    Session::new(
        Take::from_recording(save.clone(), true)?,
        scene,
        Weather::read("breeze")?,
    )
}

#[test]
fn fit_one_orbit_across_the_river_without_changing_other_shots() -> Result<()> {
    let save = recording();
    let mut scene = Scene::read(SCENE)?;
    let mill = scene.shots.iter_mut().find(|s| s.id == "bend").unwrap();
    mill.camera.azimuth = 18.;
    mill.camera.elevation = 9.;
    mill.camera.height = 3.6;
    mill.camera.distance = 22.3;
    mill.camera.fov = 47.;
    let prior = serde_json::to_value(&scene)?;
    let path = std::env::temp_dir().join(format!("fitted mill {}.json", std::process::id()));
    let result = run(setup(&save, scene)?, REQUEST, Some(&path))?;
    assert_eq!(result["before_ok"], false);
    assert_eq!(result["written"], true, "{result}");
    let bytes = fs::read(&path)?;
    assert_eq!(
        identity(&bytes),
        result["output_file_blake3_256"].as_str().unwrap()
    );
    let fixed = Scene::read(&bytes)?;
    let mut after = serde_json::to_value(&fixed)?;
    let n = fixed.shots.iter().position(|s| s.id == "bend").unwrap();
    let shot = &result["shots"][0];
    assert_eq!(shot["pointer"], format!("/shots/{n}/camera"));
    assert_eq!(shot["frames"][1]["clear"], json!([0]));
    assert_eq!(
        shot["frames"][1]["failures"][0]["missed"][0]["blocker"]["layer"]["at"],
        json!([7, 15])
    );
    assert_eq!(shot["proposal"]["camera"], after["shots"][n]["camera"]);
    after["shots"][n]["camera"] = prior["shots"][n]["camera"].clone();
    assert_eq!(prior, after);
    let checked = run(setup(&save, fixed)?, REQUEST, None)?;
    assert_eq!(checked["ok"], true);
    assert_eq!(checked["written"], false);
    assert_eq!(checked["take"], result["take"]);
    assert_eq!(checked["shots"][0]["frames"], shot["proposal"]["frames"]);
    for item in checked["shots"].as_array().unwrap() {
        assert_eq!(item["shortlisted"], 0);
        assert_eq!(item["rebuilt"], 0);
    }
    assert!(run(setup(&save, Scene::read(SCENE)?)?, REQUEST, Some(&path)).is_err());
    assert_eq!(fs::read(&path)?, bytes);
    fs::remove_file(path)?;
    Ok(())
}

#[test]
fn unavailable_or_absent_subjects_block_the_whole_export() -> Result<()> {
    let game = setup(&recording(), Scene::read(SCENE)?)?;
    let path = std::env::temp_dir().join(format!("unavailable shot {}.json", std::process::id()));
    let ask = json!({"version":1,"shots":[
        {"id":"none","subjects":[{"id":"p1","min_clear":2}]},
        {"id":"trailhead","offsets":[-1,0],"subjects":[{"id":"p2","min_clear":1}]},
        {"id":"bend","subjects":[{"id":"guardian","min_clear":1}]},
        {"id":"stones","subjects":[{"id":"mark:chalk-beacon","min_clear":5}]},
        {"id":"gate","offsets":[0,143],"subjects":[{"id":"p1","min_clear":2}]},
    ]});
    let report = run(game, &serde_json::to_vec(&ask)?, Some(&path))?;
    assert_eq!(report["ok"], false);
    assert_eq!(report["can_fit"], false);
    assert_eq!(report["shots"][0]["reason"], "unknown_shot");
    assert_eq!(report["shots"][1]["reason"], "outside_window");
    assert_eq!(
        report["shots"][2]["frames"][0]["failures"][0]["reason"],
        "absent"
    );
    assert_eq!(report["shots"][2]["shortlisted"], 0);
    assert_eq!(report["shots"][3]["ok"], true);
    assert_eq!(report["shots"][4]["reason"], "crosses_transition");
    assert!(!path.exists());
    Ok(())
}

#[test]
fn late_failure_rechecks_earlier_party_frames_with_the_same_orbit() -> Result<()> {
    let game = setup(&recording(), Scene::read(SCENE)?)?;
    let mut request = Request::parse(REQUEST)?;
    request.shots.retain(|s| s.id == "current");
    request.shots[0].offsets = vec![0, 175];
    let checks = review(&game, &request)?;
    let row = &checks[0];
    assert!(row.frames[0].ok);
    assert!(!row.frames[1].ok);
    let fit = row.replacement().expect("one common framing");
    for (before, after) in row.frames.iter().zip(&fit.frames) {
        assert_eq!(before.boundary, after.boundary);
        assert!(after.clear.iter().all(|&n| n >= 4));
    }
    assert!(row.rebuilt <= 8);
    Ok(())
}

#[test]
fn composition_requests_are_bounded_and_unambiguous() -> Result<()> {
    let original: Value = serde_json::from_slice(REQUEST)?;
    let check = |v: &Value| Request::parse(&serde_json::to_vec(v).unwrap()).is_err();
    assert!(!check(&original));
    for v in [
        json!([]),
        json!([-3, 3]),
        json!([0, 0]),
        json!([1, 0]),
        json!([0, 301]),
        json!([-301, 0]),
        json!([0, 1, 2, 3, 4, 5]),
    ] {
        let mut bad = original.clone();
        bad["shots"][1]["offsets"] = v;
        assert!(check(&bad));
    }
    for (key, value) in [
        ("id", json!("party")),
        ("extra", json!(false)),
        ("min_clear", json!(0)),
        ("min_clear", json!(6)),
    ] {
        let mut bad = original.clone();
        bad["shots"][1]["subjects"][1][key] = value;
        assert!(check(&bad));
    }
    let mut repeated = original.clone();
    repeated["shots"][1]["id"] = json!("bend");
    assert!(check(&repeated));
    repeated["shots"][1]["id"] = json!("current");
    repeated["shots"][1]["subjects"][1]["id"] = json!("p1");
    assert!(check(&repeated));
    let mut many = Vec::new();
    for i in 0..10 {
        many.push(json!({"id":format!("mark{i}"),"offsets":[-2,-1,0,1,2],
                        "subjects":[{"id":"guardian","min_clear":1}]}));
    }
    assert!(check(&json!({"version":1,"shots":many})));
    Ok(())
}
