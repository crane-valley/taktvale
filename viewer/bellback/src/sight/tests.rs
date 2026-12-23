use super::*;
use taktvale_bellback::{
    math::{X, Z},
    mesh::{STONE, WIRE},
};

fn lens() -> Lens {
    Lens {
        eye: V::default(),
        right: X,
        up: Y,
        forward: -Z,
        aspect: 1.,
        focal: 1.,
    }
}

fn wall(mesh: &mut Mesh, d: f32, material: f32) {
    let center = -Z * d;
    mesh.quad(
        [
            center - X - Y,
            center + X - Y,
            center + X + Y,
            center - X + Y,
        ],
        Z,
        0xaa7744,
        material,
    );
}

#[test]
fn sight_lines_respect_clip_planes_ownership_and_the_nearest_triangle() {
    let mut mesh = Mesh::default();
    let house = Layer::Landmark { at: [8, 1] };
    let mut groups = Vec::new();
    for (z, layer) in [
        (15., Layer::Court),
        (7., Layer::Grove),
        (4., house),
        (0.02, Layer::GroundCover),
    ] {
        wall(&mut mesh, z, STONE);
        groups.push((layer, mesh.count()));
    }
    wall(&mut mesh, 2., WIRE);
    groups.push((Layer::Activity, mesh.count()));
    let index = Index::new(&mesh.data, groups);
    let scene = Scenery { mesh, index };
    assert!(scene.hit(None, lens(), -Z * 3., None).is_none());
    assert!(scene.hit(None, lens(), -Z * 5., Some(house)).is_none());
    assert!(scene.hit(None, lens(), -Z * 5. + X * 2., None).is_none());
    let nearest = scene.hit(None, lens(), -Z * 10., None).unwrap();
    assert_eq!(nearest.layer, house);
    assert!((nearest.distance_m - 4.).abs() < 1e-4);
    assert_eq!(
        scene
            .hit(None, lens(), -Z * 10., Some(house))
            .unwrap()
            .layer,
        Layer::Grove
    );
    let mut live = Mesh::default();
    wall(&mut live, 2., STONE);
    let extra = Index::new(&live.data, [(Layer::Activity, live.count())]);
    assert_eq!(
        scene
            .hit(Some((&extra, &live)), lens(), -Z * 10., None)
            .unwrap()
            .layer,
        Layer::Activity
    );
}

#[test]
fn horizontal_probes_can_find_a_clipped_silhouette_with_a_clear_center() {
    let mut subject = Subject {
        id: "test".into(),
        points: [-Z; 3],
        span: Span::Facing(1.1),
        skip: None,
    };
    let [_, mid, _, left, right] = subject.samples(lens());
    assert_eq!(lens().project(mid), Some((0.5, 0.5)));
    assert!(lens().project(left).unwrap().0 < 0.);
    assert!(lens().project(right).unwrap().0 > 1.);
    subject.span = Span::Fixed(X * 0.8);
    let sideways = Lens { right: Z, ..lens() };
    assert_eq!(subject.samples(sideways)[4].array(), [0.8, 0., -1.]);
}

#[test]
fn repeated_composition_checks_preserve_the_save_and_round_trip_the_orbit() -> Result<()> {
    use crate::{
        Book, Scene, Source, Take, Weather,
        scene::{self, Focus},
    };
    let game = Session {
        scene: Scene::read(scene::DEFAULT.as_bytes())?,
        weather: Weather::read("gale")?,
        take: Take::load(&Source::Sample)?,
        book: Book::new()?,
    };
    let (t, mut camera) = game.camera("flare")?;
    let mut play = Playback::new(&game.take)?;
    play.seek(&game.take, t)?;
    camera.focus = Focus::Guardian;
    camera.subject = None;
    camera.height = 1.9;
    camera.distance = 3.5;
    camera.fov = 30.;
    camera.elevation = 0.;
    let narrow = game.prepare(&play, camera, game.scene.size)?;
    let before = game.describe(&play, &narrow);
    assert!(run(&game, &play, &narrow, camera, Some("p5")).is_err());
    let raw = run(&game, &play, &narrow, camera, None)?;
    assert!(raw.get("proposal").is_none());
    assert_eq!(raw["subjects"][4]["id"], "guardian");
    assert!(raw["subjects"][4]["clear"].as_u64().unwrap() < POINTS as u64);
    assert_eq!(raw["subjects"][4]["samples"][0]["status"], "outside");
    let result = run(&game, &play, &narrow, camera, Some("guardian"))?;
    let proposal = &result["proposal"];
    assert_eq!(proposal["status"], "improved");
    assert!(proposal["rebuilt"].as_u64().unwrap() <= 6);
    assert!(proposal["traced"].as_u64().unwrap() <= proposal["orbits"].as_u64().unwrap());
    let revised: Camera = serde_json::from_slice(&serde_json::to_vec(&proposal["camera"])?)?;
    revised.check()?;
    let image = game.prepare(&play, revised, game.scene.size)?;
    let checked = run(&game, &play, &image, revised, None)?;
    assert_eq!(proposal["predicted"], checked["subjects"]);
    assert_eq!(proposal["lens"], image.lens.record());
    assert_eq!(game.describe(&play, &narrow), before);
    Ok(())
}

#[test]
fn cedar_shot_keeps_the_party_and_both_structures_clear() -> Result<()> {
    use crate::{Book, Scene, Take, Weather};
    use taktvale_action::frontier::{Journal, Mission};
    let source: Value =
        serde_json::from_slice(include_bytes!("../../examples/low-tide/campaign.json"))?;
    let chapter = source["missions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["chapter"] == "cedars")
        .unwrap();
    let m = Mission::read(&serde_json::to_vec(&chapter["mission"])?).map_err(anyhow::Error::msg)?;
    let trip = Journal::new(m).map_err(anyhow::Error::msg)?;
    let game = Session {
        scene: Scene::read(include_bytes!("../../examples/low-tide/scene.json"))?,
        weather: Weather::read("gale")?,
        take: Take::scan(trip.save(), true)?,
        book: Book::new()?,
    };
    let (t, camera) = game.camera("mill")?;
    let mut play = Playback::new(&game.take)?;
    play.seek(&game.take, t)?;
    let image = game.prepare(&play, camera, game.scene.size)?;
    assert!(run(&game, &play, &image, camera, Some("guardian")).is_err());
    assert!(run(&game, &play, &image, camera, Some("mark:quarry")).is_err());
    let report = run(&game, &play, &image, camera, Some("all"))?;
    let plan = &report["proposal"];
    assert_eq!(plan["status"], "already_clear");
    assert_eq!(plan["before"], json!({"clear":30,"whole":6}));
    assert_eq!(plan["traced"], 0);
    assert_eq!(plan["orbits"], 0);
    assert_eq!(plan["rebuilt"], 0);
    assert!(plan.get("camera").is_none());
    assert_eq!(report["subjects"][4]["id"], "mark:cedar-mill");
    assert_eq!(report["subjects"][5]["id"], "mark:cedar-light");
    Ok(())
}

#[test]
fn guardian_probes_follow_the_recorded_collapse() -> Result<()> {
    use crate::{Book, Scene, Source, Take, Weather, scene};
    let game = Session {
        scene: Scene::read(scene::DEFAULT.as_bytes())?,
        weather: Weather::read("gale")?,
        take: Take::load(&Source::Sample)?,
        book: Book::new()?,
    };
    let mut play = game.playback(&game.take)?;
    let t = game.take.marks.defeat.expect("guided defeat");
    play.seek(&game.take, t - 1)?;
    let live = subjects(&game, &play)?
        .into_iter()
        .find(|s| s.id == "guardian")
        .unwrap();
    let base = metres(play.trip.game().hunt().state().boss.at, [0; 3]);
    assert!((live.points[1] - base - Y * 1.9).length() < 0.0001);
    play.seek(&game.take, t + 16)?;
    let fallen = subjects(&game, &play)?
        .into_iter()
        .find(|s| s.id == "guardian")
        .unwrap();
    let report = play.physics.as_ref().unwrap().report();
    for (probe, key) in fallen
        .points
        .into_iter()
        .zip(["head_m", "shell_m", "bell_m"])
    {
        let [x, y, z]: [f32; 3] = serde_json::from_value(report["guardian"][key].clone())?;
        assert!((probe - V(x, y, z)).length() < 0.0001);
    }
    Ok(())
}
