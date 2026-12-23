use super::super::{Book, Progress, REEDGLASS, SAMPLE, compose, guide};
use super::*;
use crate::frontier::Game;

fn edited(change: impl FnOnce(&mut Value)) -> Built<Book> {
    let mut draft: Value = serde_json::from_slice(REEDGLASS).unwrap();
    change(&mut draft);
    compose(&serde_json::to_vec(&draft).unwrap())
}

#[test]
fn valley_is_a_normal_portable_mission_with_four_independent_approaches() {
    let book = compose(REEDGLASS).unwrap();
    assert_eq!(
        guide().unwrap()["valley_outline"],
        serde_json::from_slice::<Value>(REEDGLASS).unwrap()
    );
    assert_eq!(
        compose(SAMPLE).unwrap().id(),
        "f6985ac113fbb20dc2ba1bddd1125ab09428121d3ae0c7cb3dd01a8da56f6833"
    );
    let first = &book.templates()[0];
    let second = &book.templates()[1];
    assert_eq!(first.land, book.templates()[2].land);
    assert_ne!(first.land, second.land);
    assert_eq!(
        first.routes[2],
        [
            "alder",
            "shallows",
            "windbreak",
            "arch",
            "fen-court",
            "jetty"
        ]
    );
    assert_eq!(second.spawn[3], [45, 5]);
    assert_eq!(second.costs.gear, [3, 2]);
    assert_eq!(second.land.hills.len(), 5);
    assert_eq!(second.land.props.len(), 20);
    assert_eq!(second.land.river_z, -10);
    let detached = Book::read_project(&serde_json::to_vec(&book.project()).unwrap()).unwrap();
    assert_eq!(book.id(), detached.id());
    for path in ["lanterns,weir", "lanterns,haven"] {
        let run = Progress::new(&detached).rehearse(path).unwrap();
        assert_eq!(run.report["complete"], true);
        assert_eq!(run.report["rewards"], json!([2, 2, 2, 2]));
        assert_eq!(
            run.legs[0].save.verify().unwrap().game().state().stage,
            frontier::Stage::Won
        );
        assert_eq!(run.legs.len(), 2);
    }
}

#[test]
fn renaming_endpoints_reorders_no_work_and_moving_a_hill_changes_only_its_valley() {
    let book = compose(REEDGLASS).unwrap();
    let shifted = edited(|v| {
        v["valleys"][1]["hills"][1]["rise_cm"] = json!(1000);
        v["valleys"][1]["sites"][9]["id"] = json!("other-den");
        v["valleys"][1]["sites"][10]["id"] = json!("other-beacon");
    })
    .unwrap();
    assert_ne!(book.id(), shifted.id());
    for i in [0, 2] {
        assert_eq!(book.templates()[i], shifted.templates()[i]);
    }
    let old = &book.templates()[1];
    let new = &shifted.templates()[1];
    assert_ne!(new.land.surface([29, 1]), old.land.surface([29, 1]));
    for route in &new.routes {
        assert!(route.ends_with(&["other-den".to_owned(), "other-beacon".to_owned()]));
    }
    Game::new(new.clone()).unwrap();
    let mut raw: Value = serde_json::from_slice(REEDGLASS).unwrap();
    raw["valleys"].as_array_mut().unwrap().reverse();
    assert_eq!(
        compose(&serde_json::to_vec(&raw).unwrap()).unwrap().id(),
        book.id()
    );
}

#[test]
fn diagnose_each_source_before_publishing() {
    for (path, value, code) in [
        ("/chapters/1/valley", json!("moor"), "unknown_valley"),
        ("/valleys/1/id", json!("willow-cut"), "invalid_valley"),
        ("/valleys/1/props/7/at", json!([26, 7]), "site_overlap"),
        ("/valleys/0/props/0/at", json!([45, -13]), "invalid_prop"),
        ("/valleys/0/hills/0/radius", json!(0), "invalid_hill"),
        (
            "/valleys/0/hills/0/at",
            json!([i32::MIN, 0]),
            "invalid_hill",
        ),
        ("/valleys/0/river_z", json!(i32::MAX), "land_limit"),
        ("/valleys/0/half_width", json!(0), "land_limit"),
        ("/valleys/0/party/0/at", json!([-41, 15]), "invalid_spawn"),
        (
            "/valleys/0/party/3/at",
            json!([i32::MAX, 0]),
            "invalid_spawn",
        ),
        ("/valleys/0/party/2/via/1", json!("closed"), "unknown_site"),
        (
            "/valleys/0/together/0",
            json!("fen-court"),
            "automatic_destination",
        ),
        ("/valleys/0/sites/9/at", json!([4159, 0]), "den_outside"),
        ("/valleys/0/sites/0/at", json!([4192, 0]), "invalid_site"),
        ("/valleys/0/sites/1/id", json!("ash"), "invalid_site"),
        ("/valleys/0/sites/4/at", json!([-29, 14]), "site_overlap"),
        ("/valleys/1/chill_ticks", json!(601), "mission_limit"),
        ("/valleys/1/costs/gear", json!([0, 0]), "mission_limit"),
        (
            "/valleys/1/together",
            json!(vec!["lookout"; 31]),
            "route_limit",
        ),
        (
            "/valleys/1/party/0/via",
            json!(vec!["lookout"; 30]),
            "route_limit",
        ),
    ] {
        let fail = edited(|v| *v.pointer_mut(path).unwrap() = value)
            .err()
            .unwrap();
        assert_eq!((fail.code, fail.field.as_str()), (code, path), "{path}");
    }
    let unused = edited(|v| v["chapters"][1]["valley"] = json!("willow-cut"))
        .err()
        .unwrap();
    assert_eq!(unused.code, "unused_valley");
    let typo = edited(|v| v["valleys"][0]["party"][0]["trail"] = json!([]))
        .err()
        .unwrap();
    assert_eq!(typo.code, "invalid_campaign_outline");
}

#[test]
fn cold_crossing_exposes_a_playable_and_a_failed_branch() {
    let book = edited(|v| v["valleys"][1]["chill_ticks"] = json!(30)).unwrap();
    let survey = super::super::preview(&book).unwrap();
    assert_eq!(survey["ok"], false);
    assert_eq!(survey["completed_paths"], 1);
    let failed = &survey["paths"][0]["issue"];
    assert_eq!(failed["outline_pointer"], "/chapters/1");
    assert_eq!(failed["stage"], "frozen");
}
