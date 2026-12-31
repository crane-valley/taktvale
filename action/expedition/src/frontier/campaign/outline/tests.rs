use super::*;

fn edited(edit: impl FnOnce(&mut Value)) -> Built<Book> {
    let mut value: Value = serde_json::from_slice(SAMPLE).unwrap();
    edit(&mut value);
    compose(&serde_json::to_vec(&value).unwrap())
}

#[test]
fn play_each_saltwind_route_after_detaching_the_project() {
    let book = compose(SAMPLE).unwrap();
    let data = serde_json::to_vec(&book.project()).unwrap();
    let detached = Book::read_project(&data).unwrap();
    assert_eq!(book.id(), detached.id());
    assert!(data.len() > SAMPLE.len());
    let survey = Progress::new(&detached).check().unwrap();
    assert_eq!(survey["completed_paths"], 3, "{}", survey["paths"]);
    for path in survey["paths"].as_array().unwrap() {
        let route = path["path"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<Vec<_>>()
            .join(",");
        let play = Progress::new(&book).rehearse(&route).unwrap();
        assert_eq!(play.report["complete"], true);
        assert_eq!(play.report["world_tick"], path["world_tick"]);
        assert_eq!(play.report["depot"], path["depot"]);
        assert_eq!(play.report["rewards"], path["rewards"]);
    }
}

#[test]
fn compatible_names_select_different_attack_slots_and_keep_map_settings() {
    let guide = guide().unwrap();
    let base = catalog().unwrap();
    assert_eq!(guide["catalog"], base.id());
    for map in &base.manifest.chapters {
        for foe in &base.manifest.chapters {
            let book = edited(|o|{
                o["chapters"]=json!([{"id":"outpost","title":"Outer wall","map":map.id,"encounter":foe.id,"next":[],
                    "shift":{"at_hp":250,"cycle":["crash","sweep","ripple","sweep"]}}]);
            }).unwrap();
            let m = &book.templates[0];
            let land = &base.templates[base.chapter(&map.id).unwrap()];
            let source = &base.templates[base.chapter(&foe.id).unwrap()];
            assert_eq!(m.land, land.land);
            assert_eq!(m.spawn, land.spawn);
            assert_eq!(m.routes, land.routes);
            assert_eq!(m.boss.moves, source.boss.moves);
            assert_eq!(m.boss.health, source.boss.health);
            let change = &m.boss.phases.as_ref().unwrap().shifts[0];
            let cycle: Vec<_> = change
                .cycle
                .iter()
                .map(|&i| m.boss.moves[usize::from(i)].kind)
                .collect();
            assert_eq!(json!(cycle), json!(["crash", "sweep", "ripple", "sweep"]));
            assert_eq!(m.rules, 3);
        }
    }
}

#[test]
fn compatibility_limits_and_diagnostics_precede_simulation() {
    for (path, value, code, field) in [
        ("/version", json!(2), "outline_version", "/version"),
        (
            "/catalog",
            json!("outdated"),
            "catalog_mismatch",
            "/catalog",
        ),
        (
            "/chapters/0/map",
            json!("missing"),
            "unknown_map",
            "/chapters/0/map",
        ),
        (
            "/chapters/1/encounter",
            json!("unknown"),
            "unknown_encounter",
            "/chapters/1/encounter",
        ),
        (
            "/chapters/1/next",
            json!(["sound"]),
            "chapter_edge",
            "/chapters",
        ),
        (
            "/chapters/3/health",
            json!(0),
            "invalid_health",
            "/chapters/3/health",
        ),
        (
            "/chapters/3/shift/at_hp",
            json!(1450),
            "phase_threshold",
            "/chapters/3/shift/at_hp",
        ),
        (
            "/chapters/3/shift/cycle",
            json!([]),
            "phase_cycle",
            "/chapters/3/shift/cycle",
        ),
        (
            "/first_tick",
            json!("01"),
            "invalid_world_tick",
            "/first_tick",
        ),
        (
            "/first_tick",
            json!(u64::MAX.to_string()),
            "world_tick_overflow",
            "",
        ),
        (
            "/chapters/1/pack",
            Value::Null,
            "invalid_campaign_outline",
            "",
        ),
    ] {
        let fail = edited(|o| *o.pointer_mut(path).unwrap() = value)
            .err()
            .unwrap();
        assert_eq!((fail.code, fail.field.as_str()), (code, field), "{path}");
    }
    assert_eq!(
        edited(|o| o["typo"] = true.into()).err().unwrap().code,
        "invalid_campaign_outline"
    );
    assert_eq!(
        compose(&vec![b' '; MAX_OUTLINE + 1]).err().unwrap().code,
        "input_limit"
    );
    let duplicate = std::str::from_utf8(SAMPLE)
        .unwrap()
        .replacen('{', "{\"version\":1,", 1);
    assert_eq!(
        compose(duplicate.as_bytes()).err().unwrap().code,
        "invalid_campaign_outline"
    );
}
