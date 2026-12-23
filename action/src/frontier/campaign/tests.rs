use super::*;
use crate::frontier::{SAMPLE, world::MAX_WORLD_SAVE};

fn book() -> Book {
    Manifest::read(sample::MANIFEST)
        .unwrap()
        .bind(sample::templates().unwrap())
        .unwrap()
}
fn encode(value: impl Serialize) -> Vec<u8> {
    serde_json::to_vec(&value).unwrap()
}
fn descriptor() -> Value {
    serde_json::from_slice(sample::MANIFEST).unwrap()
}

fn deliver(trip: &mut Progress, id: &str) -> WorldSave {
    let mut world = trip.start(id).unwrap();
    while !world.game().finished() {
        world.step(world.game().scripted()).unwrap();
    }
    let save = world.save().unwrap();
    assert!(encode(&save).len() <= MAX_WORLD_SAVE);
    trip.claim(id, save.clone()).unwrap();
    save
}

#[test]
fn old_missions_stay_empty_and_new_packs_are_part_of_the_mission() {
    let legacy = Mission::read(SAMPLE.as_bytes()).unwrap();
    assert!(legacy.deployment.is_none());
    assert!(json!(&legacy).get("deployment").is_none());
    assert_eq!(
        Journal::new(legacy.clone()).unwrap().game().state().camp,
        Default::default()
    );
    let mut m = json!(&legacy);
    m["format"] = 2.into();
    assert_eq!(Mission::read(&encode(&m)).unwrap_err(), "mission_version");
    m["deployment"] =
        json!({"dispatch":"a".repeat(64),"supplies":{"timber":99,"stone":7,"berries":0}});
    let actual = Mission::read(&encode(&m)).unwrap();
    assert_ne!(actual.digest(), legacy.digest());
    let log = Journal::new(actual.clone()).unwrap();
    assert_eq!(log.game().state().camp.timber, 99);
    assert_eq!(log.game().state().camp.stone, 7);
    assert!(!log.game().state().camp.fire);
    assert_eq!(log.save().verify().unwrap().save(), log.save());
    for (pointer, value) in [
        ("/format", json!(1)),
        ("/deployment/supplies/stone", json!(100)),
        ("/deployment/dispatch", json!("X".repeat(64))),
        ("/deployment/dispatch", json!("a")),
        ("/deployment/supplies", json!([0, 0, 0])),
        ("/deployment", Value::Null),
    ] {
        let mut bad = m.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert!(Mission::read(&encode(bad)).is_err(), "{pointer}");
    }
    let mut items = sample::templates().unwrap();
    items[2] = actual;
    assert_eq!(
        Manifest::read(sample::MANIFEST).unwrap().bind(items).err(),
        Some("expected_template")
    );
}

#[test]
fn replay_both_roads_and_reject_even_a_matching_final_battle_from_the_other_branch() {
    let campaign = book();
    let mut first = Progress::new(&campaign);
    assert_eq!(first.start("crown").err(), Some("chapter_locked"));
    let spark = deliver(&mut first, "spark");
    let fork = first.encode();
    assert_eq!(first.claim("spark", spark), Err("chapter_locked"));
    assert_eq!(first.encode(), fork);
    let mut second = Progress::read(&campaign, &fork).unwrap();
    assert_eq!(first.status(), second.status());
    let future = first.check().unwrap();
    assert_eq!(first.encode(), fork);
    assert_eq!(future["completed_paths"], 2);
    assert_eq!(future["trials"].as_array().unwrap().len(), 3);
    let f = deliver(&mut first, "ford");
    let q = deliver(&mut second, "quarry");
    assert_eq!(
        f.expedition()
            .mission
            .deployment
            .as_ref()
            .unwrap()
            .supplies
            .timber,
        2
    );
    assert_eq!(
        q.expedition()
            .mission
            .deployment
            .as_ref()
            .unwrap()
            .supplies
            .stone,
        2
    );
    assert_eq!(
        first.status()["depot"],
        json!({"timber":4,"stone":2,"berries":3})
    );
    assert_eq!(
        second.status()["depot"],
        json!({"timber":2,"stone":4,"berries":5})
    );
    let final_f = deliver(&mut first, "crown");
    let saved = second.encode();
    assert_eq!(
        second.claim("crown", final_f.clone()),
        Err("different_dispatch")
    );
    assert_eq!(second.encode(), saved);
    let final_q = deliver(&mut second, "crown");
    assert_eq!(final_q.expedition().trace, final_f.expedition().trace);
    assert_eq!(final_q.expedition().state, final_f.expedition().state);
    assert_ne!(final_q.expedition().source, final_f.expedition().source);
    assert_eq!(first.status()["world_tick"], "9007199254749583");
    assert_eq!(second.status()["world_tick"], "9007199254749877");
    for (index, line) in [first, second].into_iter().enumerate() {
        assert_eq!(line.check().unwrap()["trials"], json!([]));
        let path = &future["paths"][index];
        for field in ["depot", "rewards", "world_tick"] {
            assert_eq!(line.status()[field], path[field]);
        }
        for (trial, leg) in [(index, 1), (2, 2)] {
            for field in ["state", "trace", "progress", "hero_hp"] {
                assert_eq!(
                    future["trials"][trial][field],
                    line.status()["deliveries"][leg][field]
                );
            }
        }
        let report = line.status();
        assert_eq!(report["complete"], true);
        assert_eq!(report["rewards"], json!([3, 3, 3, 3]));
        assert_eq!(report["deliveries"][2]["boundary"], 2612);
        let raw = line.encode();
        assert!(raw.len() <= MAX_PROGRESS);
        let ok = Progress::read(&campaign, &raw).unwrap();
        assert_eq!(ok.status(), report);
        assert_eq!(ok.encode(), raw);
    }
}

#[test]
fn claims_check_placement_delivery_and_history_before_credit() {
    let campaign = book();
    let mut trip = Progress::new(&campaign);
    let pristine = trip.encode();
    let pending = trip.start("spark").unwrap();
    let ticket = pending.save().unwrap();
    assert_eq!(ticket, trip.start("spark").unwrap().save().unwrap());
    assert_eq!(
        trip.claim("spark", ticket.clone()),
        Err("delivery_required")
    );
    let misplaced = WorldJournal::new(
        ticket.expedition().verify().unwrap(),
        pending.anchor(),
        WorldTick(pending.first_tick().0 + 1),
    )
    .unwrap()
    .save()
    .unwrap();
    assert_eq!(trip.claim("spark", misplaced), Err("different_placement"));
    let moved = WorldJournal::new(
        ticket.expedition().verify().unwrap(),
        WorldAnchor::new(Position::from_parts([0; 3], [0; 3]).unwrap()),
        pending.first_tick(),
    )
    .unwrap()
    .save()
    .unwrap();
    assert_eq!(trip.claim("spark", moved), Err("different_placement"));
    assert_eq!(trip.encode(), pristine);
    deliver(&mut trip, "spark");
    let raw = trip.encode();
    let file: Value = serde_json::from_slice(&raw).unwrap();
    for (pointer, v) in [
        ("/version", json!(2)),
        ("/head", json!("stale")),
        ("/campaign", json!("stale")),
        ("/deliveries/0/chapter", json!("ford")),
        ("/deliveries/0/save/digest", json!("different")),
        ("/deliveries/0/save/expedition/lanes/2", json!("truncated")),
        (
            "/deliveries/0/save/expedition/mission/deployment/supplies/stone",
            json!(4),
        ),
    ] {
        let mut changed = file.clone();
        *changed.pointer_mut(pointer).unwrap() = v;
        assert!(
            Progress::read(&campaign, &encode(changed)).is_err(),
            "{pointer}"
        );
    }
    let mut extra = file.clone();
    extra["depot"] = json!(999);
    assert!(Progress::read(&campaign, &encode(extra)).is_err());
    let mut duplicate = file.clone();
    duplicate["deliveries"]
        .as_array_mut()
        .unwrap()
        .push(file["deliveries"][0].clone());
    assert_eq!(
        Progress::read(&campaign, &encode(duplicate)).err(),
        Some("chapter_locked")
    );
    let mut edited = sample::templates().unwrap();
    edited[3].boss.health += 1;
    let other = Manifest::read(sample::MANIFEST)
        .unwrap()
        .bind(edited)
        .unwrap();
    assert_eq!(Progress::read(&other, &raw).err(), Some("campaign_changed"));
}

#[test]
fn reject_invalid_chapter_graphs_names_and_caps() {
    for (pointer, v) in [
        ("/version", json!(2)),
        ("/first_tick", json!("01")),
        ("/title", json!(" ")),
        ("/chapters", json!([])),
        ("/chapters/2/id", json!("../bad")),
        ("/chapters/0/id", json!("a/b")),
        ("/chapters/1/id", json!("spark")),
        ("/chapters/0/next", json!(["ford", "ford"])),
        ("/chapters/0/next", json!(["ford"])),
        ("/chapters/1/next", json!(["spark"])),
        ("/chapters/2/next", json!(["missing"])),
        ("/chapters/0/travel_ticks", json!(4)),
        ("/chapters/0/bounty/berries", json!(100)),
        ("/chapters/0/anchor/local/2", json!(262144)),
        ("/chapters/0/fare", json!([1, 0, 0])),
    ] {
        let mut m = descriptor();
        *m.pointer_mut(pointer).unwrap() = v;
        assert!(Manifest::read(&encode(m)).is_err(), "{pointer}");
    }
    assert_eq!(
        Manifest::read(&vec![b' '; MAX_MANIFEST + 1]).err(),
        Some("input_limit")
    );
    let mut m = descriptor();
    m["first_tick"] = json!((u64::MAX - 10000).to_string());
    assert_eq!(
        Manifest::read(&encode(m))
            .unwrap()
            .bind(sample::templates().unwrap())
            .err(),
        Some("world_tick_overflow")
    );
    let mut templates = sample::templates().unwrap();
    for m in &mut templates {
        m.ticks = 36000;
    }
    assert_eq!(
        Manifest::read(sample::MANIFEST)
            .unwrap()
            .bind(templates)
            .err(),
        Some("campaign_work_limit")
    );
}

#[test]
fn reserve_fares_and_packs_together_and_show_shortages() {
    let mut m = descriptor();
    m["depot"]["timber"] = json!(99);
    m["chapters"][0]["fare"]["timber"] = json!(65);
    m["chapters"][0]["pack"]["timber"] = json!(68);
    let campaign = Manifest::read(&encode(m))
        .unwrap()
        .bind(sample::templates().unwrap())
        .unwrap();
    let trip = Progress::new(&campaign);
    let choice = &trip.status()["next"][0];
    assert_eq!(choice["ready"], false);
    assert_eq!(choice["missing"]["timber"], 34);
    assert_eq!(trip.start("spark").err(), Some("depot_shortage"));
    assert_eq!(trip.status()["depot"]["timber"], 99);
}

#[test]
fn project_binds_templates_by_id_and_never_trusts_a_source_path() {
    let expected = book();
    let mut project = expected.project();
    let decode = |v: &Value| Book::read_project(&encode(v)).map_err(|e| e.code);
    project["missions"].as_array_mut().unwrap().reverse();
    let bound = decode(&project).unwrap();
    assert_eq!(bound.id(), expected.id());
    assert_eq!(bound.project(), expected.project());
    let mut files = bound.project_files();
    let mut missions = vec![];
    for id in ["spark", "ford", "quarry", "crown"] {
        let (file, data) = files.next().unwrap();
        assert_eq!(file, format!("mission-{id}.json"));
        missions.push(Mission::read(&data).unwrap());
    }
    let (file, index) = files.next().unwrap();
    assert_eq!(file, "campaign.json");
    assert!(files.next().is_none());
    assert_eq!(
        Manifest::read(&index).unwrap().bind(missions).unwrap().id(),
        expected.id()
    );
    for (field, bad) in [
        ("/version", json!(2)),
        ("/campaign/version", json!(2)),
        ("/campaign/first_tick", json!(9007199254741111u64)),
        ("/campaign/chapters/0/id", json!("../first")),
        ("/missions/1/chapter", json!("crown")),
        ("/missions/0/chapter", json!("absent")),
        ("/missions/0/mission/format", json!(2)),
        ("/missions/0/mission/ticks", json!(0)),
    ] {
        let mut changed = project.clone();
        *changed.pointer_mut(field).unwrap() = bad;
        assert!(decode(&changed).is_err(), "{field}");
    }
    let mut path = project.clone();
    path["missions"][0]["path"] = json!("../other");
    assert!(decode(&path).is_err());
    let mut missing = project.clone();
    missing["missions"].as_array_mut().unwrap().pop();
    assert_eq!(decode(&missing).err(), Some("campaign_sources"));
    let mut duplicated = project.clone();
    duplicated["missions"]
        .as_array_mut()
        .unwrap()
        .push(project["missions"][0].clone());
    assert_eq!(decode(&duplicated).err(), Some("campaign_sources"));
    let data = String::from_utf8(encode(&project)).unwrap();
    let duplicate = format!(r#"{{"version":1,{}"#, &data[1..]);
    assert!(Book::read_project(duplicate.as_bytes()).is_err());
    assert_eq!(
        Book::read_project(&vec![0; MAX_PROJECT_BYTES + 1])
            .err()
            .map(|e| e.code),
        Some("input_limit")
    );
}
