use super::*;
use crate::{Playback, Source};

const STRIKE: &[u8] = include_bytes!("../../examples/strike.json");
const FORAGE: &[u8] = include_bytes!("../../examples/forage.json");
const ARRIVAL: &[u8] = include_bytes!("../../examples/arrival.json");

fn trail() -> Result<(Take, Scene)> {
    Ok((
        Take::expedition(&Source::Sample)?,
        Scene::read(include_bytes!("../../examples/trail.json"))?,
    ))
}

#[test]
fn sparse_capture_is_fixed_to_the_exact_event_and_seated_subject() -> Result<()> {
    let (take, scene) = trail()?;
    for (recipe, at, count) in [(STRIKE, 965, 54), (FORAGE, 137, 36), (ARRIVAL, 1624, 36)] {
        let p = Plan::compile(&take, &scene, Weather::default(), recipe)?;
        let r = &p.report;
        assert_eq!(p.views.len(), count);
        assert_eq!(r["step_ticks"], 2);
        assert_eq!(r["anchor_boundary"], at);
        let index = r["anchor_index"].as_u64().unwrap() as usize;
        let shot = scene
            .shots
            .iter()
            .find(|s| s.id == r["clip"]["shot"])
            .unwrap();
        assert_eq!(p.views[index].0, at);
        assert_eq!(r["frames"][index]["offset_ticks"], 0);
        assert_eq!(r["frames"][index]["camera"], json!(shot.camera));
        let mut play = Playback::new(&take)?;
        for (i, &(t, camera)) in p.views.iter().enumerate() {
            assert_eq!(json!(camera.subject), r["subject"]);
            play.seek(&take, t)?;
            assert_eq!(r["frames"][i]["state"], play.trip.game().digest());
            assert_eq!(r["frames"][i]["trace"], play.trip.game().trace());
            assert_eq!(t + 2 * index as u32, at + 2 * i as u32);
        }
        if recipe == FORAGE {
            assert_eq!(r["still_boundary"], 133);
            assert_eq!(r["subject"]["boundary"], 137);
            assert!(p.views.iter().all(|(_, cam)| cam.subject.is_some()));
            let mut alt = r["clip"].clone();
            alt["anchor"] = json!("shot");
            let s = Plan::compile(
                &take,
                &scene,
                Weather::default(),
                &serde_json::to_vec(&alt)?,
            )?;
            assert_eq!(s.views[index].0, 133);
            assert_eq!(s.report["event_boundary"], 137);
        }
    }
    Ok(())
}

#[test]
fn orbit_wraps_and_the_edited_shot_retains_its_angle() -> Result<()> {
    let mut request: Request = serde_json::from_slice(STRIKE)?;
    request.shot = "flare".into();
    let take = Take::load(&Source::Sample)?;
    let mut scene = Scene::read(crate::scene::DEFAULT.as_bytes())?;
    let shot = scene.shots.iter_mut().find(|s| s.id == "flare").unwrap();
    shot.camera.azimuth = 357.;
    let p = Plan::compile(
        &take,
        &scene,
        Weather::default(),
        &serde_json::to_vec(&request)?,
    )?;
    assert_eq!(p.views[22].1.azimuth, 357.);
    let last = p.views.last().unwrap().1;
    assert!((0.0..32.).contains(&last.azimuth));
    assert!((last.azimuth + 360. - p.views[0].1.azimuth - 32.).abs() < 0.0001);
    assert!((last.distance - p.views[0].1.distance + 2.3).abs() < 0.0001);
    Ok(())
}

#[test]
fn reject_missing_beats_overflow_and_implicit_cuts() -> Result<()> {
    let (take, mut scene) = trail()?;
    let compile = |scene: &Scene, s: &[u8]| Plan::compile(&take, scene, Weather::default(), s);
    for change in [
        json!({"fps":0}),
        json!({"fps":24}),
        json!({"version":2}),
        json!({"anchor":"now"}),
        json!({"shot":"unknown"}),
        json!({"frames_before":0,"frames_after":0}),
        json!({"frames_before":u32::MAX}),
        json!({"frames_after":240}),
        json!({"fps":1}),
        json!({"frames_before":33}),
        json!({"shot":"home","frames_after":1}),
        json!({"shot":"trailhead","frames_before":1}),
        json!({"arc_degrees":181}),
        json!({"distance_change_m":-13}),
        json!({"shot":"harvest","distance_change_m":12}),
        json!({"output":"../oops"}),
    ] {
        let mut request: Value = serde_json::from_slice(STRIKE)?;
        request
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        assert!(
            compile(&scene, &serde_json::to_vec(&request)?).is_err(),
            "{change}"
        );
    }
    assert!(compile(&scene, &[b' '; REQUEST_LIMIT + 1]).is_err());
    assert!(compile(&scene, br#"[1,"first-hit","event",30,5,5,0,0]"#).is_err());
    let mut play = Playback::new(&take)?;
    play.seek(&take, 960)?;
    let interrupted = Take::scan(play.trip.save(), true)?;
    assert!(Plan::compile(&interrupted, &scene, Weather::default(), STRIKE).is_err());
    scene.size = [3840, 2160];
    assert!(compile(&scene, STRIKE).is_err());
    Ok(())
}
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "needs a D3D12 device"]
fn exported_clip_checks_anchor_and_rejects_partial_or_changed_evidence() -> Result<()> {
    use crate::run;
    use std::{fs, time::SystemTime};
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let root = std::env::temp_dir().join(format!("motion {} {nonce}", std::process::id()));
    fs::create_dir(&root)?;
    let dir = root.join("take");
    let scene_path = root.join("scene.json");
    let recipe_path = root.join("clip.json");
    let single = root.join("single.png");
    let mut scene = Scene::read(crate::scene::DEFAULT.as_bytes())?;
    scene.size = [320, 180];
    scene.samples = 1;
    scene.shadow_size = 512;
    let mut recipe: Request = serde_json::from_slice(STRIKE)?;
    recipe.shot = "flare".into();
    recipe.frames_before = 1;
    recipe.frames_after = 1;
    fs::write(&scene_path, serde_json::to_vec(&scene)?)?;
    fs::write(&recipe_path, serde_json::to_vec(&recipe)?)?;
    let capture = [
        "--scene",
        scene_path.to_str().unwrap(),
        "clip",
        recipe_path.to_str().unwrap(),
        dir.to_str().unwrap(),
    ]
    .map(String::from);
    let report = run(&capture)?;
    assert_eq!(report["frames"], 3);
    assert!(run(&capture).is_err());
    assert_eq!(check(&dir)?["checked_frames"], 3);
    run(&[
        "--scene",
        scene_path.to_str().unwrap(),
        "shot",
        "flare",
        single.to_str().unwrap(),
    ]
    .map(String::from))?;
    assert_eq!(fs::read(&single)?, fs::read(dir.join(filename(1)))?);
    let extra = dir.join(filename(3));
    fs::copy(&single, &extra)?;
    assert!(check(&dir).is_err());
    fs::remove_file(extra)?;
    for leaf in [
        "frame-0000.png",
        "plan.json",
        "index.html",
        "report.json",
        "clip.json",
        "save.json",
        "wind.json",
        "scene.json",
    ] {
        let path = dir.join(leaf);
        let good = fs::read(&path)?;
        fs::remove_file(&path)?;
        assert!(check(&dir).is_err(), "{leaf}");
        let mut wrong = good.clone();
        wrong.push(b' ');
        if leaf == "report.json" {
            wrong.truncate(10);
        }
        fs::write(&path, wrong)?;
        assert!(check(&dir).is_err(), "{leaf}");
        fs::write(&path, good)?;
    }
    assert_eq!(check(&dir)?["plan_sha256"], report["plan_sha256"]);
    for name in [
        "save.json",
        "scene.json",
        "clip.json",
        "wind.json",
        "plan.json",
        "report.json",
        "index.html",
        "frame-0000.png",
        "frame-0001.png",
        "frame-0002.png",
    ] {
        fs::remove_file(dir.join(name))?;
    }
    for file in [scene_path, recipe_path, single] {
        fs::remove_file(file)?;
    }
    fs::remove_dir(dir)?;
    fs::remove_dir(root)?;
    Ok(())
}
