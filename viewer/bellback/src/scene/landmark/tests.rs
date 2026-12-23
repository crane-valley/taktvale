use crate::{Book, Scene, Session, Take, Weather, clip, scene::Focus};
use anyhow::Result;
use serde_json::json;
use taktvale_action::frontier::{campaign, crew::Recording};

const SCENE: &[u8] = include_bytes!("../../../examples/low-tide/scene.json");

fn journey(tape: Recording) -> Result<Session> {
    Ok(Session {
        take: Take::from_recording(tape, true)?,
        scene: Scene::read(SCENE)?,
        weather: Weather::read("breeze")?,
        book: Book::new()?,
    })
}

#[test]
fn only_named_shots_can_mount_on_a_known_structure() -> Result<()> {
    let scene = Scene::read(SCENE)?;
    let canonical = serde_json::to_value(&scene)?;
    let index = scene
        .shots
        .iter()
        .position(|item| item.id == "first-flame")
        .unwrap();
    let focus = json!({"landmark":"east-bank"});
    assert_eq!(canonical["shots"][index]["camera"]["focus"], focus);
    let mut v = canonical.clone();
    v["camera"]["focus"] = focus;
    assert!(Scene::read(&serde_json::to_vec(&v)?).is_err());
    for bad in [
        "",
        "pier",
        "east-bank\0",
        "éé",
        "x-123456789012345678901234567",
    ] {
        v = canonical.clone();
        v["shots"][index]["camera"]["focus"] = json!({"landmark":bad});
        assert!(Scene::read(&serde_json::to_vec(&v)?).is_err());
    }
    v = canonical;
    v["shots"][index]["camera"]["distance"] = json!(3.5);
    assert!(Scene::read(&serde_json::to_vec(&v)?).is_err());
    v["shots"][index]["camera"]["distance"] = json!(7);
    v["shots"][index]["camera"]["elevation"] = json!(85);
    v["shots"][index]["camera"]["height"] = json!(2);
    assert!(Scene::read(&serde_json::to_vec(&v)?).is_err());
    v["shots"][index]["camera"]["distance"] = json!(13);
    Scene::read(&serde_json::to_vec(&v)?)?;
    Ok(())
}

#[test]
fn a_flame_cut_is_bound_to_its_map_even_when_both_light_a_fire() -> Result<()> {
    let book =
        campaign::Book::read_project(include_bytes!("../../../examples/low-tide/campaign.json"))
            .map_err(anyhow::Error::msg)?;
    let mut legs = campaign::Progress::new(&book)
        .rehearse("wharf,cedars")
        .map_err(anyhow::Error::msg)?
        .legs
        .into_iter();
    let game = journey(Recording::Placed(legs.next().unwrap().save))?;
    let (t, camera) = game.camera("first-flame")?;
    assert!(matches!(camera.controlled().focus, Focus::Player));
    let request = serde_json::to_vec(&json!({"version":1,"anchor":"event","shot":"first-flame",
        "fps":30,"frames_before":2,"frames_after":12,"arc_degrees":0.,"distance_change_m":0.}))?;
    let clip = clip::Plan::compile(&game.take, &game.scene, game.weather, &request)?;
    let event = t - 23;
    assert_eq!(clip.views[2].0, event);
    let mut play = game.playback(&game.take)?;
    let observe = |play: &mut crate::Playback, at| -> Result<_> {
        play.seek(&game.take, at)?;
        let image = game.prepare(play, camera, game.scene.size)?;
        let record = game.describe(play, &image);
        let beacon = &record["expedition"]["landmarks"][0];
        assert_eq!(beacon["id"], "east-bank");
        Ok((
            record["camera"].clone(),
            beacon["signal"].clone(),
            crate::digest(&image.models.data),
        ))
    };
    let after = observe(&mut play, t)?;
    let before = observe(&mut play, event - 1)?;
    let rising = observe(&mut play, event + 9)?;
    assert!(before.0.is_object());
    assert_eq!(before.0, after.0);
    assert_ne!(before.2, after.2);
    assert_eq!(before.1["phase"], "pending");
    assert_eq!(rising.1["phase"], "rising");
    assert_eq!(after.1["phase"], "active");
    assert_eq!(after.1["start_boundary"], event);
    assert_eq!(after, observe(&mut play, t)?);
    let wrong = journey(Recording::Placed(legs.next().unwrap().save))?;
    assert!(wrong.take.marks.at(crate::take::Event::Fire).is_some());
    assert!(wrong.camera("first-flame").is_err());
    assert!(clip::Plan::compile(&wrong.take, &wrong.scene, wrong.weather, &request).is_err());
    assert!(
        wrong.plan()["shots"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == "first-flame" && s["status"] == "other_map")
    );
    Ok(())
}
