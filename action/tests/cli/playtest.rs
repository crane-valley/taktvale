use super::{Value, compare, golden, invoke, json, sample};

fn search(case: &Value, limit: &str, code: i32) -> Value {
    invoke(&["playtest", limit], case.to_string().as_bytes(), code)
}

fn replay(result: &Value, code: i32) {
    let trace = invoke(&["run"], result["scenario"].to_string().as_bytes(), code);
    assert_eq!(trace, result["trace"]);
    assert_eq!(trace["goals"], result["goals"]);
    assert_eq!(
        compare(&result["trace"], &trace, 0)["classification"],
        "identical"
    );
}

#[test]
fn discovers_a_joint_schedule_and_replays_it_without_search() {
    let schema = invoke(&["schema"], &[], 0);
    let mut case = schema["playtest"]["sample"].clone();
    assert_eq!(case["commands"], json!([]));
    let result = invoke(&["playtest", "--sample"], &[], 0);
    assert_eq!(
        result["search"],
        json!({"policy":"joint-dfs-v1","limit":16384,"steps":58,"prefix_ticks":0})
    );
    assert_eq!(
        result["scenario"]["commands"],
        json!([
            {"tick":0,"actor":[1,1],"action":"attack"},
            {"tick":2,"actor":[0,1],"action":"attack"}
        ])
    );
    assert_eq!(result["goals"], golden()["goals"]);
    assert_eq!(
        result["scenario_id"],
        "3721da080080f764d6245a6ca7783cccdafe19ebfddc515a78333414760cd6ae"
    );
    replay(&result, 0);
    for field in ["fighters", "goals"] {
        case[field].as_array_mut().unwrap().reverse();
    }
    assert_eq!(search(&case, "16384", 0), result);
    assert_eq!(search(&case, "58", 0)["trace"], result["trace"]);
    let partial = search(&case, "57", 5);
    assert_eq!(partial["code"], "budget_exhausted");
    assert_eq!(partial["search"]["steps"], 57);
    assert!(partial.get("scenario").is_none() && partial.get("trace").is_none());
    assert_eq!(partial["goals"].as_array().unwrap().len(), 3);
    for goal in partial["goals"].as_array().unwrap() {
        assert_eq!(goal["status"], "budget_exhausted");
        assert!(goal.get("observed").is_none());
    }
}

#[test]
fn distinguishes_the_last_unsuccessful_branch_from_a_cutoff() {
    let mut case = sample();
    case["commands"] = json!([]);
    case["ticks"] = json!(1);
    // Seven choices for each of two players, including idle.
    assert_eq!(search(&case, "48", 5)["search"]["steps"], 48);
    let result = search(&case, "49", 3);
    assert_eq!(result["search"]["steps"], 49);
    assert_eq!(result["code"], "goals_unreachable");
    replay(&result, 3);
}

#[test]
fn goals_must_hold_in_one_execution() {
    let mut case = sample();
    case["fighters"] = json!([
        {"slot":0,"side":"player","x":0,"y":0,"hp":3},
        {"slot":1,"side":"enemy","x":1,"y":0,"hp":3}
    ]);
    case["commands"] = json!([]);
    case["ticks"] = json!(2);
    case["goals"] = json!([{"actor":[0,1],"hp":3},{"actor":[1,1],"hp":0}]);
    let result = search(&case, "100", 3);
    assert_eq!(result["code"], "goals_unreachable");
    assert_eq!(result["goals"][0]["status"], "failed");
    assert_eq!(result["goals"][1]["status"], "passed");
    for goal in case["goals"].as_array().unwrap().clone() {
        case["goals"] = json!([goal]);
        replay(&search(&case, "100", 0), 0);
    }
}

#[test]
fn moves_toward_a_target_and_records_the_opposing_bot() {
    let mut case = sample();
    case["ticks"] = json!(3);
    case["fighters"] = json!([
        {"slot":0,"side":"player","x":0,"y":0,"hp":9},
        {"slot":1,"side":"enemy","x":3,"y":0,"hp":3}
    ]);
    case["commands"] = json!([]);
    case["goals"] = json!([{"actor":[1,1],"hp":0}]);
    let result = search(&case, "3", 0);
    assert_eq!(
        result["trace"]["frames"][0]["commands"],
        json!([
            {"actor":[0,1],"action":"right"},{"actor":[1,1],"action":"left"}
        ])
    );
    assert_eq!(result["scenario"]["commands"].as_array().unwrap().len(), 2);
    replay(&result, 0);
}

#[test]
fn preserves_fixed_ticks_including_gaps_and_tuned_content() {
    let mut case = sample();
    case["commands"].as_array_mut().unwrap().reverse();
    let result = search(&case, "3", 0);
    assert_eq!(result["trace"], golden());
    assert_eq!(result["search"]["prefix_ticks"], 3);
    assert_eq!(result["scenario"], sample());
    case["content"] = json!({"version":2,"enemy":[2,1],"windup":2});
    case["goals"][0]["hp"] = json!(6);
    replay(&search(&case, "3", 0), 0);
    case["ticks"] = json!(3);
    let fixed = search(&case, "1", 3);
    assert_eq!(fixed["search"]["steps"], 0);
    replay(&fixed, 3);
}

#[test]
fn validates_the_budget_goals_and_fixed_schedule_before_search() {
    for limit in ["0", "65537", "-1", "abc"] {
        assert_eq!(
            invoke(&["playtest", limit], &[], 2)["error"]["code"],
            "invalid_limit"
        );
    }
    let mut case = sample();
    case["commands"][2]["tick"] = json!(1);
    assert_eq!(search(&case, "1", 2)["error"]["reason"], "busy");
    case["goals"] = json!([]);
    assert_eq!(search(&case, "1", 2)["error"]["code"], "invalid_goals");
    case["unknown"] = json!(true);
    assert_eq!(search(&case, "1", 2)["error"]["code"], "invalid_scenario");
}

#[test]
fn keeps_advancing_when_no_players_can_act() {
    let mut case = sample();
    case["ticks"] = json!(64);
    case["fighters"] = json!([
        {"slot":0,"side":"player","x":0,"y":0,"hp":3},
        {"slot":1,"side":"enemy","x":1,"y":0,"hp":9}
    ]);
    case["commands"] = json!([]);
    case["goals"] = json!([{"actor":[0,1],"hp":0}]);
    let result = search(&case, "64", 0);
    assert_eq!(result["scenario"]["commands"], json!([]));
    assert_eq!(result["trace"]["frames"][63]["commands"], json!([]));
    replay(&result, 0);
}
