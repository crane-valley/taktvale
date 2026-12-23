mod drafts;
use super::*;
use std::{env, fs, path::PathBuf};
use taktvale_action::frontier::campaign::{Manifest, sample};

struct Sandbox(PathBuf);
impl Sandbox {
    fn new(name: &str) -> Result<Self> {
        let path = env::temp_dir().join(format!("beacon road {name} {}", std::process::id()));
        fs::create_dir(&path)?;
        let dir = Self(path);
        files::write(&dir.0, "campaign.json", sample::MANIFEST)?;
        let guide = Manifest::read(sample::MANIFEST).unwrap();
        for (name, mission) in guide.files().zip(sample::templates().unwrap()) {
            files::write(&dir.0, &name, &serde_json::to_vec(&mission)?)?;
        }
        Ok(dir)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_held_expedition_rejoins_the_same_world_and_completed_route() -> Result<()> {
    let s = Sandbox::new("hold")?;
    let book = files::load(&s.0, &[])?;
    let open = || Road::new(Progress::new(&book));
    let cut = s.0.join("cut");
    let later = s.0.join("continue");
    let direct = s.0.join("unbroken");
    let mid = practice(open(), &Tour::read("spark,quarry", Some(1000))?, 0, &cut)?;
    assert_eq!(mid["board"]["held_at"], 1000);
    assert_eq!(mid["rewards"], json!([1, 1, 1, 1]));
    let mut held = files::open(&book, None, Some(&cut))?;
    assert!(!held.cycle(true));
    assert!(held.select("ford").is_err());
    let (take, baseline) = held.departure()?;
    assert_eq!(baseline.boundary(), 1000);
    let mut scene = Scene::read(include_bytes!("../../examples/trail.json"))?;
    scene.dynamics = Scene::read(crate::scene::DEFAULT.as_bytes())?.dynamics;
    let game = crate::Session::new(take, scene, crate::Weather::read("breeze")?)?;
    let (_, resumed) = held.departure_with(|take| game.playback(take))?;
    assert_eq!(resumed.stamp(), baseline.stamp());
    let physics = resumed.physics.as_ref().unwrap().report();
    assert_eq!(physics["tick"], 1000);
    assert_eq!(physics["actors"].as_array().unwrap().len(), 4);
    assert!(Tour::read("quarry", Some(1000))?.target(0, 1000).is_err());
    let a = practice(held, &Tour::read("quarry,crown", None)?, 3, &later)?;
    let b = practice(open(), &Tour::read("spark,quarry,crown", None)?, 1, &direct)?;
    assert_eq!(a["complete"], true);
    assert_eq!(a["head"], b["head"]);
    assert_eq!(
        fs::read(later.join("progress.json"))?,
        fs::read(direct.join("progress.json"))?
    );
    assert_eq!(
        fs::read(cut.join("active.json"))?,
        fs::read(later.join("attempt-01-quarry/start.json"))?
    );
    assert!(files::open(&book, None, Some(&later))?.choice().is_none());
    let bytes = fs::read(cut.join("active.json"))?;
    fs::write(cut.join("active.json"), &bytes[..bytes.len() - 2])?;
    assert!(files::open(&book, None, Some(&cut)).is_err());
    fs::write(cut.join("active.json"), &bytes)?;
    let mut marker: Value = serde_json::from_slice(&fs::read(cut.join("resume.json"))?)?;
    marker["selected"] = json!("ford");
    fs::write(cut.join("resume.json"), serde_json::to_vec(&marker)?)?;
    assert!(files::open(&book, None, Some(&cut)).is_err());
    Ok(())
}

#[test]
fn a_choice_and_the_supply_shortfall_survive_quit_without_starting() -> Result<()> {
    let s = Sandbox::new("choose")?;
    let mut guide: Value = serde_json::from_slice(sample::MANIFEST)?;
    guide["chapters"][1]["fare"]["berries"] = json!(30);
    fs::write(s.0.join("campaign.json"), serde_json::to_vec(&guide)?)?;
    let book = files::load(&s.0, &[])?;
    let out = s.0.join("out");
    practice(
        Road::new(Progress::new(&book)),
        &Tour::read("spark", None)?,
        0,
        &out,
    )?;
    let mut camp = files::open(
        &book,
        Some(&out.join("attempt-01-spark/progress.json")),
        None,
    )?;
    assert_eq!(camp.id(), Some("quarry"));
    assert!(camp.cycle(false));
    assert_eq!(camp.id(), Some("ford"));
    assert_eq!(camp.choice().unwrap()["ready"], false);
    assert!(camp.departure().is_err());
    let paused = s.0.join("pause");
    fs::create_dir(&paused)?;
    camp.close(&paused)?;
    assert!(camp.close(&paused).is_err());
    let mut restored = files::open(&book, None, Some(&paused))?;
    assert_eq!(restored.report(), camp.report());
    assert!(restored.cycle(true));
    assert!(restored.departure().is_ok());
    assert!(files::open(&book, Some(&out.join("progress.json")), Some(&paused)).is_err());
    Ok(())
}

#[test]
fn a_failed_trip_can_retry_without_charging_the_depot_or_erasing_evidence() -> Result<()> {
    let s = Sandbox::new("retry")?;
    let first = s.0.join("mission-spark.json");
    let mut mission: Value = serde_json::from_slice(&fs::read(&first)?)?;
    mission["ticks"] = json!(2);
    mission["controls"] = json!([]);
    fs::write(first, serde_json::to_vec(&mission)?)?;
    let book = files::load(&s.0, &[])?;
    let mut road = Road::new(Progress::new(&book));
    let original = road.progress.encode();
    for n in 1..=2 {
        let (take, mut tape) = road.departure()?;
        let mut control = Control::begin(&tape, 0, true)?;
        control.turn(&mut tape, Some(Default::default()))?;
        control.turn(&mut tape, None)?;
        assert!(tape.trip.game().finished());
        road.store(&s.0, &take, &tape, &control)?;
        assert!(road.failed);
        assert_eq!(road.progress.encode(), original);
        assert_eq!(road.id(), Some("spark"));
        let attempt = s.0.join(format!("attempt-{n:02}-spark"));
        let report: Value = serde_json::from_slice(&fs::read(attempt.join("report.json"))?)?;
        assert_eq!(report["manual"]["inputs"], 1);
        assert_eq!(fs::read(attempt.join("progress.json"))?, original);
        let terminal = WorldSave::read(&fs::read(attempt.join("save.json"))?).unwrap();
        assert!(road.hold(terminal).is_err());
    }
    Ok(())
}

#[test]
fn low_tide_binds_before_play_and_preserves_the_journal() -> Result<()> {
    let s = Sandbox::new("tide")?;
    let dir = s.0.join("harbor");
    fs::create_dir(&dir)?;
    let source = Book::read_project(include_bytes!("../../examples/low-tide/campaign.json"))?;
    let scene = Scene::read(include_bytes!("../../examples/low-tide/scene.json"))?;
    assert_eq!(scene.landmarks.len(), 9);
    assert!(files::load(&s.0, &scene.landmarks).is_err());
    let mut chapters = 0;
    for (name, data) in source.project_files() {
        files::write(&dir, &name, &data)?;
        if name == "campaign.json" {
            continue;
        }
        let m = taktvale_action::frontier::Mission::read(&data).map_err(anyhow::Error::msg)?;
        let at = |cell| m.land.surface(cell).shore_cm;
        assert!(m.spawn.into_iter().all(|v| at(v) > 0));
        assert!(m.land.sites.iter().all(|s| at(s.at) > 0));
        for p in &m.land.props {
            if p.kind != taktvale_action::frontier::PropKind::Boulder {
                assert!(at(p.at) > 0, "{name} {p:?}");
            }
        }
        let id = match name.as_str() {
            "mission-wharf.json" => "trailhead",
            "mission-cedars.json" => "mill",
            "mission-slate.json" => "quarry",
            "mission-basin.json" => "basin",
            "mission-lighthouse.json" => "last-light",
            _ => panic!("Missing chapter photograph for {name}"),
        };
        let shot = scene.shots.iter().find(|s| s.id == id).unwrap();
        assert_eq!(shot.shift, 0);
        assert!(matches!(shot.event, crate::take::Event::Departure));
        let game = taktvale_action::frontier::Game::new(m.clone()).map_err(anyhow::Error::msg)?;
        let trip = taktvale_bellback::journey::Trip::new(&game, scene.seat)?;
        let lens = shot.camera.road(&trip, scene.size, &scene.landmarks);
        let mut found = false;
        for item in &scene.landmarks {
            if let Some(mark) = item.inspect(&m, lens) {
                found = true;
                assert!(at(item.at) > 134);
                for field in ["base_uv", "focus_uv", "top_uv"] {
                    let uv = mark[field].as_array().unwrap();
                    assert!(
                        uv.iter()
                            .all(|n| (0.02..=0.98).contains(&n.as_f64().unwrap())),
                        "{id} {mark}"
                    );
                }
            }
        }
        assert!(found);
        chapters += 1;
    }
    assert_eq!(chapters, 5);
    let mut unused = scene.landmarks.clone();
    unused[0].land_seed = u32::MAX;
    assert!(files::load(&dir, &unused).is_err());
    let mut moved = scene.landmarks.clone();
    moved[0].at = [0, 0];
    assert!(files::load(&dir, &moved).is_err());
    let book = files::load(&dir, &scene.landmarks)?;
    let road = Road::new(Progress::new(&book));
    let mut session = crate::Session::new(road.ticket()?, scene, crate::Weather::read("breeze")?)?;
    let (_, playback) = road.departure_with(|take| session.playback(take))?;
    let (_, camera) = session.camera("trailhead")?;
    let capture = |session: &crate::Session| -> Result<Value> {
        let frame = session.prepare(&playback, camera, session.scene.size)?;
        Ok(session.describe(&playback, &frame))
    };
    let mut marked = capture(&session)?;
    let anchors = marked["expedition"]
        .as_object_mut()
        .unwrap()
        .remove("landmarks")
        .unwrap();
    assert_eq!(anchors.as_array().unwrap().len(), 2);
    session.scene.landmarks.clear();
    let plain = capture(&session)?;
    assert!(plain["expedition"].get("landmarks").is_none());
    assert_eq!(marked["expedition"], plain["expedition"]);
    assert_eq!(marked["camera"], plain["camera"]);
    assert_eq!(marked["boundary"], plain["boundary"]);
    assert_eq!(marked["state"], plain["state"]);
    assert_eq!(marked["trace"], plain["trace"]);
    Ok(())
}

#[test]
fn reedglass_binds_its_towers_to_both_approaches() -> Result<()> {
    use taktvale_action::frontier::campaign::outline;
    let book = outline::compose(outline::REEDGLASS).unwrap();
    let scene = Scene::read(include_bytes!("../../examples/reedglass.json"))?;
    assert!(scene.expedition);
    files::validate(&book, &scene.landmarks)?;
    for (id, expected) in [
        ("lanterns", ["glass-mill", "ferry-light"]),
        ("weir", ["north-watch", "sluice"]),
        ("haven", ["glass-mill", "ferry-light"]),
    ] {
        let index = book
            .definition()
            .chapters
            .iter()
            .position(|c| c.id == id)
            .unwrap();
        let m = &book.templates()[index];
        let present = scene
            .landmarks
            .iter()
            .filter(|l| l.base(m).is_some())
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(present, expected);
    }
    let mut displaced = scene.landmarks.clone();
    displaced[0].at = [-29, 14];
    assert!(files::validate(&book, &displaced).is_err());
    Ok(())
}

#[test]
fn a_guardian_shot_follows_one_sweep_and_the_player_it_actually_hits() -> Result<()> {
    use crate::take::{AttackMoment, Event, Take};
    use taktvale_action::frontier::{campaign::outline, crew::Recording};
    use taktvale_action::hunt::Pattern;
    let bytes = include_bytes!("../../examples/last-bell.json");
    let scene = Scene::read(bytes)?;
    let (book, report) = outline::review(outline::LAST_BELL).unwrap();
    let run = Progress::new(&book)
        .rehearse("rope,tide")
        .map_err(anyhow::Error::msg)?;
    let take = Take::from_recording(Recording::Placed(run.legs[1].save.clone()), true)?;
    let at = |slot, kind, when| take.marks.at(Event::Guardian { slot, kind, when });
    let fast = &report["trials"][1]["attacks"][2];
    for (moment, column) in [
        (AttackMoment::Cast, "first_cast"),
        (AttackMoment::Active, "first_active"),
        (AttackMoment::Hit, "first_hit"),
    ] {
        let observed = at(2, Pattern::Sweep, moment).unwrap();
        assert_eq!(fast[column], observed);
    }
    assert_eq!(at(0, Pattern::Sweep, AttackMoment::Hit), None);
    assert_eq!(at(7, Pattern::Crash, AttackMoment::Cast), None);
    assert_eq!(take.marks.at(Event::Sweep), Some(1415));
    let (wide, _) = crate::resolve_view(&take, &scene, "long-arc")?;
    let (late, reel) = crate::resolve_view(&take, &scene, "reel")?;
    assert_eq!((wide, late), (1428, 1754));
    let subject = reel.subject.unwrap();
    assert_eq!(subject.boundary, 1749);
    let mut session = Progress::new(&book)
        .rehearse("rope")
        .map_err(anyhow::Error::msg)?
        .progress
        .start("tide")
        .map_err(anyhow::Error::msg)?;
    let mut target = None;
    while session.game().state().tick < subject.boundary {
        let commands = session.game().scripted();
        let events = session.step(commands).map_err(anyhow::Error::msg)?;
        if session.game().state().tick == subject.boundary {
            target = events
                .combat
                .unwrap()
                .strikes
                .iter()
                .find(|strike| strike.attacker == taktvale_action::hunt::ADVERSARY)
                .map(|strike| strike.target);
        }
    }
    assert_eq!(target, Some(subject.slot));
    let mut raw: Value = serde_json::from_slice(bytes)?;
    let camera = raw["shots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["id"] == "backhand")
        .unwrap();
    camera["event"]["guardian"]["slot"] = json!(8);
    assert!(Scene::read(&serde_json::to_vec(&raw)?).is_err());
    let first = Take::from_recording(Recording::Placed(run.legs[0].save.clone()), true)?;
    assert!(crate::resolve_view(&first, &scene, "backhand").is_err());
    Ok(())
}
