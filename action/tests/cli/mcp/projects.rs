use super::*;
#[path = "../../../examples/trial_client/paging.rs"]
mod paging;
#[path = "store.rs"]
mod store;

fn project(client: &mut Client, request: &Value, at: Option<u32>, code: i32) -> Value {
    let bytes = request.to_string();
    let (cli, reply) = if let Some(n) = at {
        (
            invoke(
                &["--read-only", "project", "inspect", &n.to_string()],
                bytes.as_bytes(),
                code,
            ),
            client.call("project_inspect", json!({"boundary":n,"request":request})),
        )
    } else {
        (
            invoke(&["--read-only", "project", "check"], bytes.as_bytes(), code),
            client.call("project_check", json!({"request":request})),
        )
    };
    let actual = paging::assemble(reply, |args| Ok(client.call("page", args))).unwrap();
    assert_eq!(cli, actual);
    cli
}

fn sample_request(game: &str) -> Value {
    json!({"version":1, "game":game,"observed":{"sample":true}})
}

fn check_refs(schema: &Value, node: &Value) {
    match node {
        Value::Object(obj) => {
            if let Some(path) = obj.get("$ref") {
                assert!(
                    schema
                        .pointer(path.as_str().unwrap().strip_prefix('#').unwrap())
                        .is_some(),
                    "{path}"
                );
            }
            for child in obj.values() {
                check_refs(schema, child);
            }
        }
        Value::Array(items) => {
            for child in items {
                check_refs(schema, child);
            }
        }
        _ => (),
    }
}

#[test]
fn project_discovery_is_opt_in_read_only_and_separate_from_result_pages() {
    let mut standard = Client::ready(&[], None);
    let mut client = Client::ready(&["--projects"], None);
    let first = client.rpc("tools/list", json!({}))["result"].take();
    let cursor = first["nextCursor"].as_str().unwrap();
    let second = client.rpc("tools/list", json!({"cursor":cursor}))["result"].take();
    assert!(second.get("nextCursor").is_none());
    let tools: Vec<_> = [&first, &second]
        .into_iter()
        .flat_map(|r| r["tools"].as_array().unwrap())
        .collect();
    assert_eq!(
        tools
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "taktvale_page",
            "taktvale_project_check",
            "taktvale_project_inspect",
            "taktvale_project_source",
            "taktvale_project_schema"
        ]
    );
    for tool in &tools {
        assert_eq!(
            tool["annotations"],
            json!({"readOnlyHint":true,"openWorldHint":false})
        );
        check_refs(&tool["inputSchema"], &tool["inputSchema"]);
    }
    let schema = invoke(&["project", "schema"], &[], 0);
    check_refs(&schema["schema"], &schema["schema"]);
    let result = &schema["result_schema"];
    check_refs(result, result);
    for name in schema["comparison"]["nullable"].as_array().unwrap() {
        let key = name.as_str().unwrap();
        let comparison = &result["properties"]["comparison"];
        assert!(comparison["required"].as_array().unwrap().contains(name));
        assert_eq!(
            comparison["properties"][key]["oneOf"][1]["$ref"],
            "#/$defs/change"
        );
    }
    let inspect = &tools[2]["inputSchema"];
    assert_eq!(
        inspect["if"]["properties"]["request"]["properties"]["game"]["const"],
        "alder-reach"
    );
    assert_eq!(inspect["then"]["properties"]["boundary"]["maximum"], 2048);
    let mut request = tools[1]["inputSchema"]["properties"]["request"].clone();
    request["$defs"] = tools[1]["inputSchema"]["$defs"].clone();
    assert_eq!(request, schema["schema"]);
    for variant in request["oneOf"].as_array().unwrap() {
        let props = &variant["properties"];
        let game = props["game"]["const"].as_str().unwrap();
        let (outcome, limit) = match game {
            "emberford" => (
                "won",
                schema["limits"]["emberford"]["max_boundary"]
                    .as_u64()
                    .unwrap(),
            ),
            "alder-reach" => ("plan_replayed", 2048),
            _ => panic!("unknown game {game}"),
        };
        let expect = &props["expect"]["properties"];
        for side in ["observed", "expected"] {
            let end = &expect[side]["properties"];
            assert_eq!(end["outcome"]["const"], outcome);
            assert_eq!(end["boundary"]["maximum"], limit);
        }
        for name in ["first_difference", "first_event_difference"] {
            let change = &expect[name]["properties"];
            assert_eq!(change["boundary"]["maximum"], limit);
            assert_eq!(change["input_index"]["maximum"], limit - 1);
        }
        let event = &expect["first_event_difference"]["properties"];
        assert_eq!(event["kind"]["const"], "events");
        assert_eq!(event["boundary"]["minimum"], 1);
    }
    for variant in tools[2]["inputSchema"]["properties"]["request"]["oneOf"]
        .as_array()
        .unwrap()
    {
        assert!(variant["properties"].get("expect").is_none());
    }
    let discovery = paging::assemble(client.call("project_schema", json!({})), |args| {
        Ok(client.call("page", args))
    })
    .unwrap();
    assert_eq!(discovery, schema);
    assert_eq!(schema["limits"]["alder-reach"]["max_boundary"], 2048);
    assert_eq!(schema["exit_codes"]["incomplete"], 5);
    for (game, kind, end, sample) in [
        ("emberford", "mission", 3518, true),
        ("alder-reach", "brief", 83, false),
    ] {
        let editor = paging::assemble(
            client.call("project_source", json!({"game":game})),
            |args| Ok(client.call("page", args)),
        )
        .unwrap();
        assert_eq!(
            editor,
            invoke(&["--read-only", "project", "source", game], &[], 0)
        );
        assert!(editor["request"]["observed"][kind].is_object());
        assert_eq!(editor["sample_matches_source"], sample);
        let check = project(&mut client, &editor["request"], None, 0);
        assert_eq!(check["observed"]["position"]["boundary"], end);
    }
    assert_eq!(
        client.call("project_source", json!({"game":"other"}))["error"]["code"],
        "unsupported_game"
    );
    for params in [
        json!({"cursor":"stale"}),
        json!({"cursor":cursor,"start":0}),
        json!({"cursor":null}),
    ] {
        assert_eq!(client.rpc("tools/list", params)["error"]["code"], -32602);
    }
    assert_eq!(
        standard.rpc("tools/list", json!({"cursor":cursor}))["error"]["code"],
        -32602
    );
    assert_eq!(
        client.call("page", json!({"revision":cursor,"offset":0}))["error"]["code"],
        "stale_page"
    );
    for name in [
        "taktvale_save",
        "taktvale_windup_apply",
        "taktvale_project_capture",
        "taktvale_run",
    ] {
        assert_eq!(
            client.rpc("tools/call", json!({"name":name}))["error"]["code"],
            -32602
        );
    }
    assert_eq!(
        standard.rpc("tools/call", json!({"name":"taktvale_project_check"}))["error"]["code"],
        -32602
    );
    assert_eq!(
        invoke(&["--read-only", "project", "capture"], &[], 2)["error"]["code"],
        "unsupported_operation"
    );
    for grant in ["--allow-save", "--allow-apply"] {
        let out = Command::new(env!("CARGO_BIN_EXE_taktvale"))
            .args(["mcp", "--projects", grant, &"0".repeat(64)])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
}

#[test]
fn check_and_inspect_reproduce_the_native_position_state_and_history() {
    let mut client = Client::ready(&["--projects"], None);
    for (game, cmd, kind, n) in [
        ("emberford", "frontier", "tick", 6),
        ("alder-reach", "camp", "input_cursor", 9),
    ] {
        let request = sample_request(game);
        let zero = project(&mut client, &request, Some(0), 0);
        assert!(zero["observed"]["transition"].is_null());
        let result = project(&mut client, &request, Some(n), 0);
        let run = &result["observed"];
        assert_eq!(
            run["position"],
            json!({"kind":kind,"boundary":n,"oldest":0,"at_end":false})
        );
        assert_eq!(run["work"]["inputs"], n);
        let native = invoke(&[cmd, "inspect", &(n - 1).to_string(), "--sample"], &[], 0);
        assert_eq!(run["trace"], native["trace"]);
        assert_eq!(run["view"], native["after"]);
        assert_eq!(run["transition"]["input"], native["input"]);
        assert_eq!(
            run["transition"]["events"],
            native[if cmd == "camp" { "reply" } else { "events" }]
        );
        assert_eq!(
            run["state"],
            if cmd == "camp" {
                native["after"]["state"].clone()
            } else {
                native["state"].clone()
            }
        );
        let end = project(&mut client, &request, None, 0);
        let legacy = invoke(&[cmd, "run", "--sample"], &[], 0);
        assert_eq!(end["observed"]["trace"], legacy["trace"]);
        assert_eq!(
            end["observed"]["state"],
            if cmd == "camp" {
                legacy["final"]["state"].clone()
            } else {
                legacy["state"].clone()
            }
        );
        assert_eq!(end["observed"]["position"]["at_end"], true);
    }
}

#[test]
fn both_games_locate_first_affected_boundary_with_the_same_contract() {
    let mut client = Client::ready(&["--projects"], None);
    let mut mission = invoke(&["frontier", "sample"], &[], 0)["mission"].take();
    mission["ticks"] = json!(100);
    let mut plan = invoke(&["camp", "sample"], &[], 0)["plan"].take();
    plan["inputs"] = json!([{"advance":2},{"advance":1},{"advance":3}]);
    let mut camp =
        json!({"version":1,"game":"alder-reach","observed":{"plan":plan},"expected":{"plan":plan}});
    camp["observed"]["plan"]["inputs"][1]["advance"] = json!(2);
    let mut journey = json!({"version":1,"game":"emberford","observed":{"mission":mission},"expected":{"mission":mission}});
    journey["observed"]["mission"]["controls"] =
        json!([{"tick":4,"ticks":1,"slot":0,"input":{"x":0,"z":0,"button":"use"}}]);
    for (request, index, path) in [(&camp, 1, "/advance"), (&journey, 4, "/0/button")] {
        let before = project(&mut client, request, Some(index), 0);
        assert!(before["comparison"]["first_difference"].is_null());
        assert_eq!(before["comparison"]["revision_changed"], true);
        let at = project(&mut client, request, Some(index + 1), 3);
        let first = &at["comparison"]["first_difference"];
        assert_eq!(first["kind"], "input");
        assert_eq!(first["input_index"], index);
        assert_eq!(first["boundary"], index + 1);
        assert_eq!(first["path"], path);
        assert_ne!(first["expected"], first["observed"]);
        let end = project(&mut client, request, None, 3);
        assert_eq!(end["comparison"]["first_difference"], *first);
    }
    journey["observed"]["mission"]["controls"] = json!([]);
    journey["observed"]["mission"]["chill_ticks"] = json!(15);
    let cooled = project(&mut client, &journey, Some(16), 3);
    let state = &cooled["comparison"]["first_difference"];
    assert_eq!(state["kind"], "state");
    assert_eq!(state["boundary"], 15);
    assert_eq!(state["path"], "/game/team/0/warmth");
    let mut shorter = camp;
    shorter["observed"]["plan"]["inputs"] = json!([{"advance":2}]);
    let partial = project(&mut client, &shorter, None, 5);
    assert!(partial["comparison"]["first_difference"].is_null());
    assert_eq!(partial["comparison"]["through"], 1);
    assert_eq!(
        partial["unavailable"],
        json!({"code":"prefix_unavailable","side":"observed","boundary":2})
    );
    assert_eq!(partial["observed"]["view"]["tick"], 2);
    assert_eq!(partial["observed"]["position"]["boundary"], 1);
    shorter["observed"]["plan"]["map"]["content"] = json!(2);
    let initial = project(&mut client, &shorter, Some(0), 3);
    assert_eq!(initial["comparison"]["first_difference"]["boundary"], 0);
    assert!(initial["comparison"]["first_difference"]["input_index"].is_null());
    assert_eq!(initial["comparison"]["content_changed"], true);
    assert_eq!(initial["comparison"]["first_difference"]["path"], "/map");
}

#[test]
fn an_initial_map_change_does_not_hide_later_inputs_or_receipts() {
    let mut client = Client::ready(&["--projects"], None);
    let brief: Value =
        serde_json::from_str(include_str!("../../../settlement/content/hearthstead.json")).unwrap();
    let map = invoke(&["camp", "compose"], brief.to_string().as_bytes(), 0)["plan"]["map"].take();
    let mut request = json!({"version":1,"game":"alder-reach","expected":{"brief":brief},"observed":{"brief":brief}});
    request["observed"]["brief"]["map"] = map;
    request["observed"]["brief"]["map"]["recipes"]["hearth"][0] = json!(2);
    let before = project(&mut client, &request, Some(70), 3);
    let change = &before["comparison"];
    assert_eq!(change["first_state_difference"], change["first_difference"]);
    assert_eq!(change["first_difference"]["path"], "/map");
    for field in [
        "first_input_difference",
        "first_event_difference",
        "first_placement_difference",
    ] {
        assert_eq!(change.get(field), Some(&Value::Null));
    }
    let at = project(&mut client, &request, Some(71), 3);
    let end = project(&mut client, &request, None, 3);
    let diff = &end["comparison"];
    assert_eq!(diff["through"], 83);
    assert_eq!(end["observed"]["position"]["boundary"], 85);
    assert_eq!(diff["first_difference"], change["first_difference"]);
    assert_eq!(diff["first_input_difference"]["boundary"], 71);
    assert_eq!(
        diff["first_event_difference"],
        json!({"boundary":71,"input_index":70,"kind":"events",
        "path":"/receipts/0/effect","expected":"moved","observed":{"harvested":{"count":1,"item":"timber","source":120}}})
    );
    for field in ["first_input_difference", "first_event_difference"] {
        assert_eq!(at["comparison"][field], diff[field]);
    }
    request["expect"] = json!({"first_difference":diff["first_difference"],
        "first_event_difference":diff["first_event_difference"],
        "expected":{"outcome":"plan_replayed","boundary":83},"observed":{"outcome":"plan_replayed","boundary":85}});
    let pinned = project(&mut client, &request, None, 0);
    assert_eq!(pinned["comparison"]["expectation_matched"], true);
    assert_eq!(pinned["unavailable"]["boundary"], 84);
    request["expect"]["first_event_difference"]["expected"] = json!("incorrect");
    assert_eq!(
        project(&mut client, &request, None, 3)["comparison"]["expectation_matched"],
        false
    );
}

#[test]
fn a_pinned_change_requires_the_exact_values_and_both_successful_ends() {
    let mut client = Client::ready(&["--projects"], None);
    let mut request = invoke(&["project", "source", "emberford"], &[], 0)["request"].take();
    request["expected"] = json!({"sample":true});
    request["observed"]["mission"]["boss"]["moves"][1]["damage"] = json!(33);
    let result = project(&mut client, &request, None, 3);
    request["expect"] = json!({"first_difference":result["comparison"]["first_difference"],
        "observed":{"outcome":"won","boundary":3370},"expected":{"outcome":"won","boundary":3518}});
    assert_eq!(
        project(&mut client, &request, None, 0)["comparison"]["expectation_matched"],
        true
    );
    for (path, value) in [
        ("/expect/observed/boundary", json!(3519)),
        ("/expect/expected/boundary", json!(3517)),
        ("/expect/first_difference/observed", json!(-1)),
        ("/observed/mission/boss/moves/1/damage", json!(35)),
        ("/observed/mission/costs/fire/0", json!(5)),
        ("/observed/mission/ticks", json!(1300)),
    ] {
        let mut bad = request.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert_eq!(
            project(&mut client, &bad, None, 3)["comparison"]["expectation_matched"],
            false
        );
    }
    for (path, value) in [
        ("/expect", json!(null)),
        ("/expect/first_difference", json!({})),
        ("/expect/first_difference/input_index", json!(0)),
        ("/expect/observed/outcome", json!("frozen")),
        ("/expect/expected/outcome", json!("plan_replayed")),
    ] {
        let mut bad = request.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert_eq!(
            project(&mut client, &bad, None, 2)["error"]["field"],
            "expect"
        );
    }
    project(&mut client, &request, Some(1232), 2);
    request.as_object_mut().unwrap().remove("expected");
    project(&mut client, &request, None, 2);
}

#[test]
fn an_absent_pin_fails_even_if_the_completed_replays_have_different_lengths() {
    let mut client = Client::ready(&["--projects"], None);
    let mut pair = json!({"game":"alder-reach","version":1,
        "observed":{"brief":{"version":1,"steps":[{"advance":1}]}},
        "expected":{"brief":{"version":1,"steps":[{"advance":1},{"advance":2}]}}});
    project(&mut client, &pair, None, 5);
    pair["expect"] = json!({
        "expected":{"outcome":"plan_replayed","boundary":2},
        "observed":{"outcome":"plan_replayed","boundary":1},
        "first_difference":{"kind":"input","boundary":1,"input_index":0,"path":"/advance","expected":1,"observed":2}
    });
    let unfulfilled = project(&mut client, &pair, None, 3);
    assert_eq!(unfulfilled["comparison"]["expectation_matched"], false);
    assert_eq!(unfulfilled["unavailable"]["boundary"], 2);
    for (path, value) in [
        ("/expect/expected/boundary", json!(2049)),
        ("/expect/observed/outcome", json!("won")),
        ("/expect/first_difference/kind", json!("placement")),
    ] {
        let mut bad = pair.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert_eq!(
            project(&mut client, &bad, None, 2)["error"]["field"],
            "expect"
        );
    }
    pair["expect"]["first_difference"]["boundary"] = json!(0);
    pair["expect"]["first_difference"]["input_index"] = Value::Null;
    for kind in ["input", "events"] {
        pair["expect"]["first_difference"]["kind"] = json!(kind);
        assert_eq!(
            project(&mut client, &pair, None, 2)["error"]["field"],
            "expect"
        );
    }
}

#[test]
fn a_missing_optional_map_does_not_mask_brief_errors() {
    let mut client = Client::ready(&["--projects"], None);
    let mut doc = json!({"game":"alder-reach","version":1,
        "observed":{"brief":{"version":1,"steps":[{"advance":0}]}}});
    assert_eq!(
        project(&mut client, &doc, None, 2)["error"],
        json!({"code":"invalid_step","field":"observed/brief/steps"})
    );
    doc["observed"]["brief"] = json!({"version":99,"steps":[{"advance":1}]});
    assert_eq!(
        project(&mut client, &doc, None, 2)["error"],
        json!({"code":"brief_version","field":"observed/brief/version"})
    );
    doc["a/b~"] = json!(true);
    assert_eq!(
        project(&mut client, &doc, None, 2)["error"]["field"],
        "a~1b~0"
    );
}

#[test]
fn a_short_checkpoint_does_not_hide_a_known_loss_on_either_side() {
    let mut client = Client::ready(&["--projects"], None);
    let mut mission = invoke(&["frontier", "sample"], &[], 0)["mission"].take();
    mission["costs"]["fire"][0] = json!(5);
    let save = invoke(
        &["frontier", "checkpoint", "7"],
        mission.to_string().as_bytes(),
        0,
    )["save"]
        .take();
    for (short, long) in [("expected", "observed"), ("observed", "expected")] {
        let request = json!({"version":1,"game":"emberford",(short):{"save":save},(long):{"mission":mission}});
        let result = project(&mut client, &request, None, 3);
        assert_eq!(result[long]["outcome"], "frozen");
        assert_eq!(result[short]["outcome"], "verified_checkpoint");
        assert!(result["comparison"]["first_difference"].is_null());
        assert_eq!(
            result["unavailable"],
            json!({"code":"prefix_unavailable","side":short,"boundary":8})
        );
        project(&mut client, &request, Some(8), 5);
    }
}

#[test]
fn a_recipe_edit_can_change_an_event_before_any_input_changes() {
    let mut client = Client::ready(&["--projects"], None);
    let mut mission = invoke(&["frontier", "sample"], &[], 0)["mission"].take();
    mission["costs"]["gear"][0] = json!(99);
    let request = json!({"version":1,"game":"emberford",
        "expected":{"sample":true},"observed":{"mission":mission}});
    let before = project(&mut client, &request, Some(377), 0);
    assert!(before["comparison"]["first_difference"].is_null());
    assert_eq!(before["comparison"]["content_changed"], true);
    let after = project(&mut client, &request, Some(378), 3);
    assert_eq!(
        after["observed"]["transition"]["input"],
        after["expected"]["transition"]["input"]
    );
    assert_eq!(
        after["comparison"]["first_difference"],
        json!({"boundary":378,"input_index":377,"kind":"events",
            "path":"/actions/0/effect","expected":"forged","observed":"shortage"})
    );
}

#[test]
fn a_hidden_combat_start_does_not_mask_the_change_in_stamina() {
    let mut client = Client::ready(&["--projects"], None);
    let mut mission = invoke(&["frontier", "sample"], &[], 0)["mission"].take();
    mission["controls"] = json!([
        {"tick":901,"ticks":1,"slot":0,"input":{"x":0,"z":0,"button":"dodge"}},
        {"tick":917,"ticks":1,"slot":0,"input":{"x":0,"z":0,"button":"heavy"}}
    ]);
    let mut pair = json!({"version":1,"game":"emberford",
        "expected":{"mission":mission},"observed":{"mission":mission}});
    pair["observed"]["mission"]["weapons"]["heavy"]["cost"] = json!(100);
    let result = project(&mut client, &pair, Some(918), 3);
    assert_eq!(
        result["observed"]["transition"],
        result["expected"]["transition"]
    );
    assert_eq!(
        result["comparison"]["first_difference"],
        json!({"boundary":918,"input_index":917,"kind":"state",
            "path":"/battle/members/0/stamina","expected":45,"observed":78})
    );
}

#[test]
fn a_saved_expedition_stops_at_the_verified_prefix_and_checks_the_suffix() {
    let mut client = Client::ready(&["--projects"], None);
    let save = invoke(&["frontier", "checkpoint", "16", "--sample"], &[], 0)["save"].take();
    let mut request = json!({"version":1,"game":"emberford","observed":{"save":save}});
    let end = project(&mut client, &request, None, 0);
    assert_eq!(end["observed"]["trace"], save["trace"]);
    assert_eq!(end["observed"]["state"], save["state"]);
    assert_eq!(end["observed"]["position"]["boundary"], 16);
    request["expected"] = json!({"sample":true});
    let verified = project(&mut client, &request, Some(6), 0);
    assert_eq!(verified["observed"]["work"]["save_verified_inputs"], 16);
    assert_eq!(verified["comparison"]["content_changed"], false);
    let unavailable = project(&mut client, &request, Some(18), 5);
    assert_eq!(unavailable["unavailable"]["boundary"], 17);
    assert_eq!(unavailable["expected"]["position"]["boundary"], 18);
    request["observed"]["save"]["trace"] = json!("0".repeat(64));
    let rejected = project(&mut client, &request, Some(0), 2);
    assert_eq!(
        rejected["error"],
        json!({"code":"replay_diverged","field":"observed"})
    );
    assert!(rejected.get("observed").is_none());
}

#[test]
fn the_brief_and_its_compiled_plan_agree_including_large_results() {
    let mut client = Client::ready(&["--projects"], None);
    let brief = invoke(&["camp", "brief"], &[], 0)["camp_brief"].take();
    let plan = invoke(&["camp", "compose"], brief.to_string().as_bytes(), 0)["plan"].take();
    let request = json!({"version":1,"game":"alder-reach","observed":{"brief":brief},"expected":{"plan":plan}});
    let checked = project(&mut client, &request, None, 0);
    assert_eq!(checked["observed"]["state"], checked["expected"]["state"]);
    assert_eq!(checked["observed"]["trace"], checked["expected"]["trace"]);
    assert_eq!(checked["comparison"]["revision_changed"], true);
    assert_eq!(checked["comparison"]["content_changed"], false);
    assert!(checked["comparison"]["first_difference"].is_null());
    let mut plan = invoke(&["camp", "sample"], &[], 0)["plan"].take();
    plan["inputs"] = json!(
        (2..=32)
            .flat_map(|n| (1..=4)
                .map(move |seat| json!({"issue":{"id":[seat,1,n],"task":{"walk":[1,0]}}})))
            .collect::<Vec<_>>()
    );
    let pair =
        json!({"version":1,"game":"alder-reach","expected":{"plan":plan},"observed":{"plan":plan}});
    let long = project(&mut client, &pair, Some(124), 0);
    assert!(long.to_string().len() > 16_384);
    assert_eq!(long["comparison"]["through"], 124);
    let past = project(&mut client, &pair, Some(125), 5);
    assert_eq!(past["unavailable"]["side"], "both");
}

#[test]
fn invalid_edits_locate_the_source_and_do_not_quote_user_values() {
    let mut client = Client::ready(&["--projects"], None);
    let base = invoke(&["project", "source", "emberford"], &[], 0)["request"].take();
    let mut request = base.clone();
    request["observed"]["mission"]["boss"]["moves"][1]["damage"] = json!(-1);
    let rejected = project(&mut client, &request, None, 2);
    assert_eq!(
        rejected["error"],
        json!({"code":"invalid_mission","field":"observed/mission/boss/moves/1/damage"})
    );
    request["expected"] = base["observed"].clone();
    request["observed"] = json!({"sample":true});
    request["expected"]["mission"]["boss"]["moves"][1]
        .as_object_mut()
        .unwrap()
        .remove("damage");
    assert_eq!(
        project(&mut client, &request, None, 2)["error"]["field"],
        "expected/mission/boss/moves/1/damage"
    );
    request["expected"]["mission"]["boss"]["moves"][1]["bad/~key"] = json!("never echoed");
    let unknown = project(&mut client, &request, None, 2);
    assert_eq!(
        unknown["error"]["field"],
        "expected/mission/boss/moves/1/bad~1~0key"
    );
    assert!(!unknown.to_string().contains("never echoed"));
    request["unrecognized"] = json!(true);
    assert_eq!(
        project(&mut client, &request, None, 2)["error"]["field"],
        "unrecognized"
    );
    for raw in [
        b"{\n\"version\": invalid}".as_slice(),
        b"{\n\"version\":1,\"version\":2}",
    ] {
        let invalid = invoke(&["project", "check"], raw, 2);
        assert_eq!(invalid["error"]["location"][0], 2);
        assert!(invalid["error"]["location"][1].as_u64().unwrap() > 1);
    }
}

#[test]
fn no_paths_or_writes_and_no_success_for_invalid_or_incomplete_requests() {
    let mut client = Client::ready(&["--projects"], None);
    let mut mission = invoke(&["frontier", "sample"], &[], 0)["mission"].take();
    mission["ticks"] = json!(7);
    let request = json!({"version":1,"game":"emberford","observed":{"mission":mission}});
    let short = project(&mut client, &request, None, 5);
    assert!(short["unavailable"].is_null());
    assert_eq!(short["observed"]["outcome"], "unfinished");
    assert_eq!(short["observed"]["position"]["boundary"], 7);
    let save = invoke(
        &["frontier", "checkpoint", "7"],
        mission.to_string().as_bytes(),
        0,
    )["save"]
        .take();
    let incomplete = json!({"version":1,"game":"emberford","observed":{"save":save},"expected":{"mission":mission}});
    let paired = project(&mut client, &incomplete, None, 5);
    assert_eq!(paired["observed"]["outcome"], "verified_checkpoint");
    assert_eq!(paired["expected"]["outcome"], "unfinished");
    for rejected in [
        json!({"version":2,"game":"emberford","observed":{"sample":true}}),
        json!({"version":1,"game":"other","observed":{"sample":true}}),
        json!({"version":1,"game":"emberford","observed":{"plan":{}}}),
        json!({"version":1,"game":"alder-reach","observed":{"sample":true,"path":"../x"}}),
        json!({"version":1,"game":"alder-reach","observed":{"sample":true},"expected":null}),
        json!({"version":1,"game":"alder-reach","observed":{"sample":true},"grant":"write"}),
        json!({"version":1,"game":"alder-reach","observed":{"plan":{"file":"x"}}}),
        json!({"version":1,"game":"emberford","observed":{"sample":false}}),
    ] {
        project(&mut client, &rejected, None, 2);
    }
    project(&mut client, &sample_request("alder-reach"), Some(2049), 2);
    let duplicate =
        br#"{"version":1,"game":"alder-reach","observed":{"sample":false,"sample":true}}"#;
    assert_eq!(
        invoke(&["project", "check"], duplicate, 2)["error"]["code"],
        "invalid_project_request"
    );
    // Exceed the limit by more than a typical 64 KiB pipe can buffer.
    let huge =
        json!({"version":1,"game":"alder-reach","observed":{"plan":{"data":"x".repeat(700_000)}}});
    let schema = invoke(&["project", "schema"], &[], 0);
    assert_eq!(
        project(&mut client, &huge, None, 2)["error"],
        json!({"code":"input_limit","max_bytes":schema["max_bytes"]})
    );
    assert_eq!(
        client.call("project_check", json!({"request":request,"path":"other"}))["error"]["code"],
        "unknown_argument"
    );
    assert_eq!(
        client.call(
            "project_inspect",
            json!({"boundary":"--sample","request":request})
        )["error"]["code"],
        "invalid_argument"
    );
}

#[test]
fn world_checkpoints_keep_exact_clocks_and_compare_placement_only_when_available() {
    let mut client = Client::ready(&["--projects"], None);
    let world =
        invoke(&["frontier", "world", "checkpoint", "--sample"], &[], 0)["world_save"].take();
    let save = invoke(&["frontier", "checkpoint", "8", "--sample"], &[], 0)["save"].take();
    let place = |first: &str| {
        let placement = json!({"expedition":save,"anchor":world["anchor"],"first_tick":first});
        invoke(
            &["frontier", "world", "checkpoint"],
            placement.to_string().as_bytes(),
            0,
        )["world_save"]
            .take()
    };
    let mut request = json!({"version":1,"game":"emberford",
        "expected":{"save":save},"observed":{"world_save":place("9007199254740991")}});
    let at = project(&mut client, &request, Some(4), 0);
    assert_eq!(
        at["observed"]["position"]["placement"]["world_tick"],
        "9007199254740995"
    );
    assert_eq!(at["comparison"]["placement_compared"], false);
    assert_eq!(at["expected"]["view"], at["observed"]["view"]);
    request["expected"] = json!({"world_save":place("9007199254740992")});
    let changed = project(&mut client, &request, None, 3);
    assert_eq!(changed["comparison"]["placement_compared"], true);
    assert_eq!(
        changed["comparison"]["first_difference"]["kind"],
        "placement"
    );
    assert_eq!(
        changed["comparison"]["first_placement_difference"],
        changed["comparison"]["first_difference"]
    );
    assert_eq!(changed["comparison"]["first_difference"]["boundary"], 0);
    assert_eq!(changed["observed"]["outcome"], "verified_checkpoint");
    request["observed"]["world_save"]["world_tick"] = json!("4");
    assert_eq!(
        project(&mut client, &request, Some(0), 2)["error"]["code"],
        "clock_mismatch"
    );
}

#[test]
fn briefs_follow_the_native_compilers_and_report_the_rejected_step() {
    let mut client = Client::ready(&["--projects"], None);
    let mut brief = invoke(&["frontier", "brief"], &[], 0)["expedition_brief"].take();
    let save = invoke(&["frontier", "compose"], brief.to_string().as_bytes(), 0)["save"].take();
    let mut request =
        json!({"version":1,"game":"emberford","observed":{"brief":brief},"expected":{"save":save}});
    let at = project(&mut client, &request, Some(972), 0);
    assert_eq!(at["observed"]["trace"], at["expected"]["trace"]);
    assert_eq!(at["observed"]["position"]["boundary"], 972);
    let cue = brief["sheet"]["cues"][0].clone();
    brief["sheet"]["cues"] = json!([cue, cue]);
    let failure = invoke(&["frontier", "compose"], brief.to_string().as_bytes(), 2);
    request["observed"]["brief"] = brief;
    let error = project(&mut client, &request, None, 2);
    assert_eq!(error["error"]["detail"], failure["error"]);
    assert_eq!(error["error"]["field"], "observed");
    let bad = json!({"version":1,"steps":[{"take":{"from":"missing","item":"timber","count":1,"player":1}}]});
    let failure = invoke(&["camp", "compose"], bad.to_string().as_bytes(), 3);
    let mut request = json!({"version":1,"game":"alder-reach","observed":{"sample":true},"expected":{"brief":bad}});
    let error = project(&mut client, &request, Some(0), 3);
    assert_eq!(error["error"]["field"], "expected");
    assert_eq!(error["error"]["detail"], failure["problem"]);
    assert_eq!(error["error"]["detail"]["step"], 0);
    request["expected"]["brief"]["steps"][0] = json!({"walk":[1,[5,5]]});
    assert_eq!(
        project(&mut client, &request, None, 2)["error"]["code"],
        "invalid_camp_brief"
    );
}

#[test]
#[ignore = "Run in release mode for local wire size and latency observations"]
fn measure_discovery_and_first_inspection() {
    use std::time::Instant;
    for (game, legacy, args, boundary) in [
        ("emberford", "frontier_inspect", json!({"tick":5}), 6),
        ("alder-reach", "camp_inspect", json!({"index":8}), 9),
    ] {
        let mut reference = None;
        for trial in 0..6 {
            for projects in [trial % 2 == 1, trial % 2 == 0] {
                let (name, input) = if projects {
                    (
                        "project_inspect",
                        json!({"boundary":boundary, "request":sample_request(game)}),
                    )
                } else {
                    (legacy, args.clone())
                };
                let mut client = Client::ready(if projects { &["--projects"] } else { &[] }, None);
                let (bytes, start) = (client.wire_bytes, client.serial);
                let clock = Instant::now();
                let catalog =
                    paging::discover(
                        |params| Ok(client.rpc("tools/list", params)["result"].take()),
                    )
                    .unwrap();
                let discovered = client.wire_bytes - bytes;
                let full_name = format!("taktvale_{name}");
                assert!(
                    catalog["tools"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|tool| tool["name"] == full_name)
                );
                let result = paging::assemble(client.call(name, input), |page| {
                    Ok(client.call("page", page))
                })
                .unwrap();
                let elapsed = clock.elapsed();
                assert_eq!(result["status"], "ok");
                let (view, trace) = if projects {
                    (&result["observed"]["view"], &result["observed"]["trace"])
                } else {
                    (&result["after"], &result["trace"])
                };
                assert!(view.is_object() && trace.is_string());
                assert_eq!(
                    reference.get_or_insert_with(|| (view.clone(), trace.clone())),
                    &(view.clone(), trace.clone())
                );
                println!(
                    "{}",
                    json!({"game":game, "projects":projects,"trial":trial,
                    "catalog_bytes":discovered, "total_bytes":client.wire_bytes-bytes,
                    "calls":client.serial-start,"elapsed_us":elapsed.as_micros()})
                );
            }
        }
    }
}
