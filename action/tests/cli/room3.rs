use super::*;

pub(super) fn scene() -> Value {
    serde_json::from_str(include_str!("../../examples/lantern-tor.json")).unwrap()
}

fn request(op: &str, case: &Value, code: i32) -> Value {
    invoke(
        &["--read-only", "room3", op],
        case.to_string().as_bytes(),
        code,
    )
}

#[test]
fn every_beacon_and_the_whole_route_are_reproducible() {
    let scene = scene();
    assert_eq!(invoke(&["room3", "sample"], &[], 0)["scene"], scene);
    let result = invoke(&["room3", "run", "--sample"], &[], 0);
    assert_eq!(
        result["trajectory"],
        "b5cf0fc3ffda80d5a9b1f8b96df6272b2e1434190f44f123285c40e3e2d59623"
    );
    assert_eq!(result["state"]["tick"], 306);
    assert_eq!(result["first_step"], 28);
    assert_eq!(result["first_wall"], 134);
    assert_eq!(
        result["pickups"],
        json!([{"tick":42,"id":1},{"tick":152,"id":2},{"tick":270,"id":3}])
    );
    assert_eq!(result, request("run", &scene, 0));
    let step = invoke(&["room3", "inspect", "28", "--sample"], &[], 0);
    assert_eq!(step["frame"]["events"]["contacts"][0]["step_up"], 1024);
    let impact = invoke(
        &["room3", "inspect", "134"],
        scene.to_string().as_bytes(),
        0,
    );
    assert_eq!(
        impact["frame"]["events"]["contacts"][0],
        json!({
            "solid":3,"axis":"x","requested":384,"moved":256,"at":[-5632,0,-4096],"step_up":0
        })
    );
    assert_eq!(impact["solids"].as_array().unwrap().len(), 2);
    assert_eq!(impact["frame"]["before"]["tick"], 134);
    assert_eq!(impact["frame"]["after"]["tick"], 135);
    let mut shuffled = scene.clone();
    shuffled["solids"].as_array_mut().unwrap().reverse();
    shuffled["beacons"].as_array_mut().unwrap().reverse();
    assert_eq!(result, request("run", &shuffled, 0));
    assert_eq!(
        request("compare", &json!({"expected":scene,"observed":shuffled}), 0)["identical"],
        true
    );
}

#[test]
fn disabling_the_jump_is_a_reproducible_missed_goal() {
    let scene = scene();
    let mut changed = scene.clone();
    changed["route"][2]["jump"] = json!(false);
    let missed = request("run", &changed, 3);
    assert_eq!(missed["complete"], false);
    assert_eq!(missed["state"]["lit"], 1);
    let report = request("compare", &json!({"expected":scene,"observed":changed}), 3);
    assert_eq!(report["layouts"][0], report["layouts"][1]);
    assert_eq!(report["first"]["input"]["tick"], 142);
    assert_eq!(report["first"]["events"]["tick"], 142);
    assert_eq!(report["first"]["state"]["tick"], 143);
    changed = scene.clone();
    changed["route"].as_array_mut().unwrap().pop();
    assert_eq!(
        request("compare", &json!({"expected":scene,"observed":changed}), 3)["first"]["input"]["tick"],
        282
    );
    changed = scene.clone();
    changed["solids"][11]["max"][1] = json!(15000);
    let different = request("compare", &json!({"expected":scene,"observed":changed}), 3);
    assert_ne!(different["layouts"][0], different["layouts"][1]);
    assert!(different["first"]["state"].is_null());
    changed = scene.clone();
    changed["spawn"][2] = json!(32770);
    assert_eq!(
        request("compare", &json!({"expected":scene,"observed":changed}), 3)["first"]["state"]["tick"],
        0
    );
}

#[test]
fn invalid_geometry_or_overlong_routes_are_not_game_failures() {
    let sample = scene();
    for (key, value, code) in [
        ("spawn", json!([0, 0, 0]), "initial_overlap"),
        ("spawn", json!([i64::MAX, 1, 0]), "region_overflow"),
        ("return_y", json!(0), "invalid_return_height"),
        ("route", json!([]), "invalid_route"),
        (
            "route",
            json!([{"ticks":3601,"x":0,"z":0,"jump":false}]),
            "invalid_route",
        ),
        (
            "solids",
            json!([sample["solids"][0], sample["solids"][0]]),
            "invalid_solids",
        ),
        ("beacons", json!([]), "invalid_beacons"),
        (
            "beacons",
            json!([sample["beacons"][0], sample["beacons"][0]]),
            "invalid_beacons",
        ),
        ("format", json!(2), "unsupported_version"),
        ("file", json!("elsewhere"), "invalid_scene"),
    ] {
        let mut edited = sample.clone();
        edited[key] = value;
        assert_eq!(request("run", &edited, 2)["error"]["code"], code);
    }
    assert_eq!(
        invoke(&["room3", "inspect", "306", "--sample"], &[], 2)["error"]["code"],
        "invalid_tick"
    );
    let mut edge = sample.clone();
    edge["spawn"] = json!([(1i64 << 49) - 1, 10000, 10000]);
    edge["route"][0]["x"] = json!(1);
    assert_eq!(request("run", &edge, 2)["error"]["code"], "region_overflow");
    let mut fall = sample.clone();
    fall["route"] = json!([{"x":0,"z":1,"jump":false,"ticks":120}]);
    assert_eq!(request("run", &fall, 3)["returns"], 1);
}

#[test]
fn placement_returns_a_replayable_scene_and_a_full_width_clock() {
    let first = (u64::MAX - 306).to_string();
    let target = ["room3", "place", "4096000000", "0", "-4096000000", &first];
    let placed = invoke(
        &[
            "--read-only",
            "room3",
            "place",
            "4096000000",
            "0",
            "-4096000000",
            &first,
            "--sample",
        ],
        &[],
        0,
    );
    assert_eq!(placed, invoke(&target, scene().to_string().as_bytes(), 0));
    assert_eq!(placed["world"]["first_tick"], first);
    assert_eq!(placed["world"]["end_tick"], u64::MAX.to_string());
    assert_eq!(
        placed["scene"]["spawn"],
        json!([4_096_000_000_i64, 0, -4_096_000_000_i64])
    );
    let result = request("run", &placed["scene"], 0);
    let original = request("run", &scene(), 0);
    assert_eq!(placed["source_layout"], original["layout"]);
    assert_ne!(result["layout"], original["layout"]);
    for (name, value) in placed["run"].as_object().unwrap() {
        assert_eq!(&result[name], value);
    }
    for name in ["first_step", "first_wall", "returns", "pickups", "complete"] {
        assert_eq!(result[name], original[name]);
    }
    let feet = &result["state"]["body"]["feet"];
    for i in 0..3 {
        let value =
            feet["region"][i].as_i64().unwrap() * (64 * 4096) + feet["local"][i].as_i64().unwrap();
        assert_eq!(placed["world"]["final_feet"][i], value);
    }
    let restored = invoke(
        &["room3", "place", "-20480", "0", "32768"],
        placed["scene"].to_string().as_bytes(),
        0,
    );
    assert_eq!(restored["scene"], scene());
    assert_eq!(restored["run"]["trajectory"], original["trajectory"]);
    assert_eq!(restored["world"]["first_tick"], "0");
    let mut changed = scene();
    changed["route"][2]["jump"] = json!(false);
    let miss = invoke(&target, changed.to_string().as_bytes(), 0);
    assert_eq!(miss["run"]["complete"], false);
    assert_eq!(
        request("run", &miss["scene"], 3)["trajectory"],
        miss["run"]["trajectory"]
    );
}

#[test]
fn placement_refuses_overflow_and_bad_inputs_before_returning_a_scene() {
    use taktvale_action::space3::LIMIT;
    let late = (u64::MAX - 305).to_string();
    for (x, t, code) in [
        ("0", &late[..], "tick_overflow"),
        ("0", "01", "invalid_world_tick"),
        ("0", "+1", "invalid_world_tick"),
        ("0", "18446744073709551616", "invalid_world_tick"),
        ("1.25", "0", "invalid_coordinate"),
        ("562949953421312", "0", "region_overflow"),
        ("-562949953421312", "0", "region_overflow"),
    ] {
        let rejected = invoke(&["room3", "place", x, "0", "0", t, "--sample"], &[], 2);
        assert_eq!(rejected["error"]["code"], code);
        assert!(rejected.get("scene").is_none());
    }
    let trailing = invoke(
        &[
            "--read-only",
            "room3",
            "place",
            "0",
            "0",
            "0",
            "0",
            "--sample",
            "extra",
        ],
        &[],
        2,
    );
    assert_eq!(trailing["error"]["code"], "usage");
    let overlong = vec![b' '; 65537];
    assert_eq!(
        invoke(&["room3", "place", "0", "0", "0"], &overlong, 2)["error"]["code"],
        "input_limit"
    );
    let mut fall = scene();
    fall["route"] = json!([{"x":0,"z":1,"jump":false,"ticks":100}]);
    let error = invoke(
        &["room3", "place", "0", "0", &(LIMIT - 25_000).to_string()],
        fall.to_string().as_bytes(),
        2,
    );
    assert_eq!(error["error"]["code"], "region_overflow");
    assert!(error["error"]["tick"].as_u64().unwrap() < 100);
    assert!(error.get("scene").is_none());
}
