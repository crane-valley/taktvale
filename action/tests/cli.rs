use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const SAMPLE: &[u8] = include_bytes!("../examples/crossfire.json");
const TRACE: &[u8] = include_bytes!("crossfire.trace.json");

fn invoke(args: &[&str], input: &[u8], code: i32) -> Value {
    invoke_in(args, input, code, None)
}

fn invoke_in(args: &[&str], input: &[u8], code: i32, dir: Option<&std::path::Path>) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_taktvale"));
    if let Some(path) = dir {
        command.current_dir(path);
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let sent = child.stdin.take().unwrap().write_all(input);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stderr.is_empty());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    if let Err(err) = sent {
        assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
        if matches!(args, ["--read-only", "project", "write", _, _]) {
            // The access check can reject this command before reading any input.
            assert_eq!(code, 4);
            assert_eq!(result["error"]["code"], "write_denied");
        } else {
            // The bounded reader stops after the first excess byte, even if the pipe is still full.
            assert_eq!(code, 2);
            assert_eq!(result["error"]["code"], "input_limit");
            let limit = result["error"]["max_bytes"].as_u64().unwrap();
            assert!(input.len() as u64 > limit);
        }
    }
    assert_eq!(result["api"], 1);
    assert_eq!(
        result["status"],
        match code {
            0 => "ok",
            2 => "invalid",
            3 => "failed",
            4 => "refused",
            5 => "incomplete",
            _ => unreachable!(),
        }
    );
    if args == ["run", "--sample"] {
        assert_eq!(output.stdout, TRACE);
    }
    result
}

fn sample() -> Value {
    serde_json::from_slice(SAMPLE).unwrap()
}

#[test]
fn game_editing_help_is_a_read_only_entry_point() {
    let help = invoke(&["--help"], &[], 0);
    for args in [&["help"][..], &["-h"], &["--read-only", "--help"]] {
        assert_eq!(invoke(args, &[], 0), help);
    }
    assert_eq!(help["quickstart"], "docs/game-editing.md");
    for path in [
        "frontier sample",
        "camp compose",
        "project source",
        "project schema",
        "project store-schema",
        "project recover",
        "project write",
    ] {
        assert!(help["commands"][path].is_string());
    }
    assert_eq!(help["project"]["write_requires"], "host_approval");
    let example = &help["project"]["example"];
    let checked = invoke(
        &["--read-only", "project", "check"],
        example.to_string().as_bytes(),
        0,
    );
    assert_eq!(checked["game"], "emberford");
    assert_eq!(checked["observed"]["position"]["boundary"], 3518);

    for (command, title, game, source, file, bytes) in [
        (
            "frontier",
            "Emberford",
            "emberford",
            "mission",
            "action/examples/emberford.json",
            include_str!("../examples/emberford.json"),
        ),
        (
            "camp",
            "Alder Reach",
            "alder-reach",
            "brief",
            "action/examples/hearthstead.json",
            include_str!("../examples/hearthstead.json"),
        ),
    ] {
        let entry = &help["games"][command];
        assert_eq!(entry["title"], title);
        assert_eq!(entry["project"], game);
        assert_eq!(entry["source"], source);
        assert_eq!(entry["file"], file);
        let document: Value = serde_json::from_str(bytes).unwrap();
        let request = json!({"version":1, "game":game, "observed":{source:document}});
        let editable = invoke(&["--read-only", "project", "source", game], &[], 0);
        assert_eq!(editable["request"], request);
        assert_eq!(entry["sample_matches_file"], game == "emberford");
        assert_eq!(
            entry["sample_matches_file"],
            editable["sample_matches_source"]
        );
        let seen = invoke(
            &["--read-only", "project", "inspect", "1"],
            request.to_string().as_bytes(),
            0,
        );
        assert_eq!(seen["observed"]["position"]["boundary"], 1);
    }
    for args in [&[][..], &["--help", "extra"], &["--unknown"]] {
        assert_eq!(invoke(args, &[], 2)["error"]["code"], "usage");
    }
}

#[test]
fn offline_discovery_and_replay() {
    let schema = invoke(&["schema"], &[], 0);
    assert_eq!(schema["schema"]["properties"]["ticks"]["maximum"], 64);
    assert_eq!(schema["max_bytes"], 65536);
    let mut case = invoke(&["sample"], &[], 0)["sample"].take();
    assert_eq!(case, sample());
    let trace = invoke(&["run", "--sample"], &[], 0);
    assert_eq!(trace["frames"].as_array().unwrap().len(), 6);
    for key in ["fighters", "commands", "goals"] {
        case[key].as_array_mut().unwrap().reverse();
    }
    assert_eq!(invoke(&["run"], case.to_string().as_bytes(), 0), trace);
    for t in 0..6 {
        let single = invoke(&["inspect", &t.to_string(), "--sample"], &[], 0);
        assert_eq!(single["frames"], json!([trace["frames"][t]]));
        assert_eq!(single["goals"], trace["goals"]);
        if t > 0 {
            assert_eq!(
                trace["frames"][t - 1]["after"],
                trace["frames"][t]["before"]
            );
        }
    }
}

#[test]
fn failures_keep_all_goals_even_when_inspecting_an_early_tick() {
    let mut case = sample();
    case["goals"][0]["hp"] = json!(4);
    let result = invoke(&["inspect", "0"], case.to_string().as_bytes(), 3);
    assert_eq!(
        result["goals"][0],
        json!({"code":"hp_mismatch","actor":[0,1],"status":"failed","expected":4,"observed":3})
    );
    assert_eq!(result["goals"][2]["status"], "passed");
}

#[test]
fn reject_bad_envelopes_and_limits() {
    for (args, data, code) in [
        (vec!["run"], b"{".to_vec(), "invalid_scenario"),
        (vec!["run"], vec![b' '; 65537], "input_limit"),
        (vec!["inspect", "6", "--sample"], vec![], "invalid_tick"),
        (vec!["run", "--sample", "extra"], vec![], "usage"),
        (vec!["inspect", "-1"], vec![], "invalid_tick"),
        (
            vec!["run"],
            br#"[1,1,1,6,[],[],[]]"#.to_vec(),
            "invalid_scenario",
        ),
        (
            vec!["run"],
            br#"{"ticks":6,"ticks":6}"#.to_vec(),
            "invalid_scenario",
        ),
    ] {
        assert_eq!(invoke(&args, &data, 2)["error"]["code"], code);
    }
    for (key, value, code) in [
        ("content", json!(2), "unsupported_version"),
        ("format", json!(0), "unsupported_version"),
        ("rules", json!(2), "unsupported_version"),
        ("ticks", json!(65), "tick_limit"),
        ("ticks", json!(2), "invalid_schedule"),
        ("goals", json!([]), "invalid_goals"),
        ("fighters", json!([]), "invalid_roster"),
        ("unknown", json!(true), "invalid_scenario"),
    ] {
        let mut case = sample();
        case[key] = value;
        assert_eq!(
            invoke(&["run"], case.to_string().as_bytes(), 2)["error"]["code"],
            code
        );
    }
}

#[test]
fn illegal_actions_return_no_partial_trace() {
    for (actor, tick, reason) in [
        ([0, 2], 2, "stale_id"),
        ([1, 1], 4, "stale_id"),
        ([2, 1], 0, "enemy_controlled"),
        ([0, 1], 0, "duplicate_command"),
        ([0, 1], 1, "busy"),
    ] {
        let mut case = sample();
        case["commands"][2] = json!({"actor":actor,"tick":tick,"action":"attack"});
        let result = invoke(&["inspect", "0"], case.to_string().as_bytes(), 2);
        assert!(result.get("frames").is_none());
        assert_eq!(result["error"]["reason"], reason);
        assert_eq!(result["error"]["tick"], tick);
    }
}

#[test]
fn full_budget_replays() {
    let mut case = sample();
    case["ticks"] = json!(64);
    let mut bytes = case.to_string().into_bytes();
    bytes.resize(65536, b' ');
    let result = invoke(&["run"], &bytes, 0);
    assert_eq!(result["frames"][63]["after"]["tick"], 64);
}

fn compare(expected: &Value, observed: &Value, code: i32) -> Value {
    let request = json!({"expected":expected,"observed":observed});
    invoke(&["compare"], &serde_json::to_vec(&request).unwrap(), code)
}

fn golden() -> Value {
    serde_json::from_slice(TRACE).unwrap()
}

#[test]
fn compare_two_runs_reports_input_state_and_event_independently() {
    let expected = invoke(&["run", "--sample"], &[], 0);
    let mut case = sample();
    case["commands"].as_array_mut().unwrap().remove(0);
    let observed = invoke(&["run"], &serde_json::to_vec(&case).unwrap(), 0);
    let result = compare(&expected, &observed, 3);
    assert_eq!(result["classification"], "input_changed");
    // Removing the dodge moves the hit from tick 2 to tick 1 in the same window.
    assert_eq!(result["goals_equal"], true);
    let first = &result["first"];
    assert_eq!(
        first["input"],
        json!({"tick":0,"slot":0,"expected":{"actor":[0,1],"action":"dodge"},"observed":null})
    );
    assert_eq!(
        first["state"],
        json!({"tick":0,"phase":"after","state_tick":1,"path":"/slots/0/fighter/dodge_until","expected_id":[0,1],"observed_id":[0,1],"expected":2,"observed":0})
    );
    assert_eq!(first["event"]["tick"], 1);
    assert_eq!(first["event"]["index"], 0);
    assert_eq!(first["event"]["expected"]["hit"]["target"], json!([1, 1]));
    assert_eq!(first["event"]["observed"]["hit"]["target"], json!([0, 1]));
    assert_eq!(first["decision"], Value::Null);
}

#[test]
fn a_goal_failure_alone_does_not_change_the_simulation() {
    let mut case = sample();
    case["goals"][0]["hp"] = json!(4);
    let observed = invoke(&["run"], &serde_json::to_vec(&case).unwrap(), 3);
    let result = compare(&golden(), &observed, 0);
    assert_eq!(result["classification"], "identical");
    assert_eq!(result["first_tick"], Value::Null);
    assert_eq!(result["goals_equal"], false);
    assert_eq!(
        result["first"],
        json!({"input":null,"decision":null,"state":null,"event":null})
    );
}

#[test]
fn repeated_hits_and_damage_precede_a_later_input_change() {
    let expected = golden();
    let mut observed = expected.clone();
    let duplicate = expected["frames"][1]["events"][0].clone();
    observed["frames"][1]["events"]
        .as_array_mut()
        .unwrap()
        .push(duplicate.clone());
    for (t, phase) in [(1, "after"), (2, "before")] {
        observed["frames"][t][phase]["slots"][1]["fighter"]["hp"] = json!(1);
    }
    observed["frames"][2]["commands"][0]["action"] = json!("left");
    let result = compare(&expected, &observed, 3);
    assert_eq!(result["classification"], "divergence");
    assert_eq!(result["first_tick"], 1);
    assert_eq!(result["first"]["input"]["tick"], 2);
    assert_eq!(
        result["first"]["event"],
        json!({"tick":1,"index":2,"expected":null,"observed":duplicate})
    );
    let state = &result["first"]["state"];
    assert_eq!(state["tick"], 1);
    assert_eq!(state["path"], "/slots/1/fighter/hp");
    assert_eq!(state["expected"], 3);
    assert_eq!(state["observed"], 1);
    let reverse = compare(&observed, &expected, 3);
    assert_eq!(reverse["first"]["event"]["expected"], duplicate);
    assert_eq!(reverse["first"]["event"]["observed"], Value::Null);
}

#[test]
fn equal_inputs_expose_order_ai_and_hidden_state_changes() {
    let expected = golden();
    let mut observed = expected.clone();
    observed["frames"][3]["events"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    let result = compare(&expected, &observed, 3);
    assert_eq!(result["classification"], "divergence");
    assert_eq!(result["first"]["event"]["tick"], 3);
    assert_eq!(result["first"]["event"]["index"], 0);
    assert_eq!(result["first"]["state"], Value::Null);
    let mut observed = expected.clone();
    observed["frames"][0]["commands"][2]["action"] = json!("up");
    let result = compare(&expected, &observed, 3);
    assert_eq!(result["classification"], "divergence");
    assert_eq!(result["first"]["input"], Value::Null);
    assert_eq!(
        result["first"]["decision"]["observed"]["actor"],
        json!([2, 1])
    );
    let mut observed = expected.clone();
    observed["frames"][1]["after"]["slots"][1]["fighter"]["attack"]["hit"][2] = Value::Null;
    let result = compare(&expected, &observed, 3);
    assert_eq!(
        result["first"]["state"]["path"],
        "/slots/1/fighter/attack/hit/2"
    );
    assert_eq!(result["first"]["state"]["expected"], 1);
}

#[test]
fn distinguish_starting_states_and_different_horizons() {
    let expected = golden();
    let mut case = sample();
    case["fighters"][0]["hp"] = json!(13);
    let changed = invoke(&["run"], &serde_json::to_vec(&case).unwrap(), 3);
    let result = compare(&expected, &changed, 3);
    assert_eq!(result["classification"], "initial_state_changed");
    assert_eq!(result["first"]["state"]["phase"], "before");
    assert_eq!(result["first"]["state"]["state_tick"], 0);
    let mut case = sample();
    case["ticks"] = json!(5);
    let short = invoke(&["run"], &serde_json::to_vec(&case).unwrap(), 3);
    let result = compare(&expected, &short, 3);
    assert_eq!(result["classification"], "duration_changed");
    assert_eq!(result["first_tick"], 5);
    assert_eq!(result["ticks"], json!({"expected":6,"observed":5}));
}

#[test]
fn compare_rejects_incomplete_and_malformed_records() {
    let expected = golden();
    let inspect = invoke(&["inspect", "3", "--sample"], &[], 0);
    let error = &compare(&expected, &inspect, 2)["error"];
    assert_eq!(error["field"], "observed");
    assert_eq!(error["code"], "incomplete_trace");
    for (pointer, value, code) in [
        ("/api", json!(2), "unsupported_version"),
        ("/rules", json!(2), "unsupported_version"),
        ("/goals", json!([]), "invalid_goals"),
        ("/goals/0/status", json!("failed"), "invalid_goals"),
        ("/frames/0/before/tick", json!(1), "invalid_frame"),
        ("/frames/0/commands/1/actor", json!([0, 1]), "invalid_frame"),
        (
            "/frames/1/events/0/hit/attacker",
            json!([2, 2]),
            "invalid_frame",
        ),
        ("/frames/0/before/slots", json!([]), "invalid_comparison"),
    ] {
        let mut bad = expected.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert_eq!(compare(&bad, &expected, 2)["error"]["code"], code);
    }
    let mut bad = expected.clone();
    bad["frames"][0]["before"]["extra"] = json!(false);
    assert_eq!(
        compare(&bad, &expected, 2)["error"]["code"],
        "invalid_comparison"
    );
    assert_eq!(
        invoke(&["compare", "--sample"], &[], 2)["error"]["code"],
        "usage"
    );
}

#[test]
fn comparison_accepts_two_full_runs_and_enforces_its_own_byte_budget() {
    let schema = invoke(&["schema"], &[], 0);
    assert_eq!(schema["compare"]["max_bytes"], 524288);
    assert_eq!(
        schema["compare"]["schema"]["required"],
        json!(["expected", "observed"])
    );
    let mut case = sample();
    case["ticks"] = json!(64);
    let run = invoke(&["run"], &serde_json::to_vec(&case).unwrap(), 0);
    let mut input = serde_json::to_vec(&json!({"expected":run,"observed":run})).unwrap();
    assert!(input.len() > 65536);
    input.resize(524288, b' ');
    assert_eq!(invoke(&["compare"], &input, 0)["goals_equal"], true);
    input.push(b' ');
    assert_eq!(
        invoke(&["compare"], &input, 2)["error"],
        json!({"code":"input_limit","max_bytes":524288})
    );
}

#[test]
fn report_empty_slot_generations_before_same_tick_inputs() {
    let expected = golden();
    let mut observed = expected.clone();
    observed["frames"][2]["before"]["slots"][3]["generation"] = json!(2);
    observed["frames"][2]["commands"][0]["action"] = json!("right");
    let result = compare(&expected, &observed, 3);
    assert_eq!(result["classification"], "divergence");
    assert_eq!(result["first_tick"], 2);
    let state = &result["first"]["state"];
    assert_eq!(state["phase"], "before");
    assert_eq!(state["path"], "/slots/3/generation");
    assert_eq!(state["expected_id"], json!([3, 1]));
    assert_eq!(state["observed_id"], json!([3, 2]));
}

fn failing_case() -> Value {
    let mut case = sample();
    case["goals"][0]["hp"] = json!(4);
    case
}

#[test]
fn reduce_preserves_all_hp_results_and_discards_only_unnecessary_inputs() {
    let input = failing_case().to_string();
    let report = invoke(&["reduce"], input.as_bytes(), 0);
    assert_eq!(invoke(&["reduce"], input.as_bytes(), 0), report);
    let artifact = &report["artifact"];
    assert_eq!(artifact["original"], failing_case());
    assert_eq!(
        artifact["signature"],
        json!({"code":"hp_mismatch","actor":[0,1],"expected":4,"observed":3})
    );
    assert_eq!(artifact["field"], "goals.hp");
    assert_eq!(artifact["search"]["exhausted"], false);
    let reduced = &artifact["reduced"];
    assert_eq!(
        reduced["commands"],
        json!([sample()["commands"][1], sample()["commands"][2]])
    );
    let a = invoke(&["run"], input.as_bytes(), 3);
    let b = invoke(&["run"], reduced.to_string().as_bytes(), 3);
    assert_eq!(a["goals"], b["goals"]);
}

#[test]
fn reduce_restarts_from_legal_states_and_respects_the_search_bound() {
    let mut case = failing_case();
    case["goals"] = json!([{"actor":[2,1],"hp":11}]);
    case["ticks"] = json!(64);
    let input = case.to_string();
    let short = invoke(&["reduce", "1"], input.as_bytes(), 0);
    assert_eq!(
        short["artifact"]["search"],
        json!({"limit":1,"attempts":1,"exhausted":true})
    );
    assert_eq!(short["artifact"]["reduced"], case);
    let result = invoke(&["reduce"], input.as_bytes(), 0);
    let reduced = &result["artifact"]["reduced"];
    assert_eq!(reduced["ticks"], 6);
    assert_eq!(
        invoke(&["run"], reduced.to_string().as_bytes(), 3)["goals"][0]["observed"],
        0
    );
    case["goals"] = json!([{"actor":[0,1],"hp":9}]);
    case["commands"] = json!([]);
    case["ticks"] = json!(1);
    let result = invoke(&["reduce"], case.to_string().as_bytes(), 0);
    let reduced = &result["artifact"]["reduced"];
    assert_eq!(reduced["fighters"].as_array().unwrap().len(), 2);
    assert_eq!(reduced["fighters"][1]["side"], "enemy");
}

#[test]
fn reject_passing_invalid_and_unbounded_reduction_requests() {
    assert_eq!(
        invoke(&["reduce"], SAMPLE, 2)["error"]["code"],
        "no_failure"
    );
    for limit in ["0", "1025", "x"] {
        assert_eq!(
            invoke(&["reduce", limit], &[], 2)["error"]["code"],
            "invalid_limit"
        );
    }
    let mut bad = failing_case();
    bad["commands"][0]["actor"] = json!([0, 2]);
    assert_eq!(
        invoke(&["reduce"], bad.to_string().as_bytes(), 2)["error"]["reason"],
        "stale_id"
    );
    for id in ["../case", "C:\\outside", "abcd", &"A".repeat(64)] {
        assert_eq!(
            invoke(&["replay", id], &[], 4)["error"]["code"],
            "invalid_artifact_id"
        );
    }
}

#[test]
fn explicit_save_and_replay_verify_the_exact_artifact() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("taktvale-replay-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let local = |args: &[&str], input: &[u8], code| invoke_in(args, input, code, Some(&dir));
    let mut report = local(&["reduce"], failing_case().to_string().as_bytes(), 0);
    let id = report["id"].as_str().unwrap().to_owned();
    let bytes = serde_json::to_vec(&report).unwrap();
    let name = format!("taktvale-{id}.json");
    let path = dir.join(&name);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert_eq!(
        local(&["replay", &id], &[], 2)["error"]["code"],
        "artifact_missing"
    );
    report["artifact"]["reduced"]["ticks"] = json!(3);
    assert_eq!(
        local(&["save", &id], report.to_string().as_bytes(), 4)["error"]["code"],
        "artifact_mismatch"
    );
    assert!(!path.exists());
    assert_eq!(local(&["save", &id], &bytes, 0)["file"], name);
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        local(&["save", &id], &bytes, 4)["error"]["code"],
        "artifact_exists"
    );
    assert_eq!(fs::read(&path).unwrap(), saved);
    for (args, label) in [
        (vec!["replay", id.as_str()], "reduced"),
        (vec!["replay", id.as_str(), "--original"], "original"),
    ] {
        let result = local(&args, &[], 3);
        assert_eq!(result["case"], label);
        assert_eq!(result["reproduced"], true);
        assert_eq!(result["recorded"], result["observed"]);
        assert_eq!(result["runner"], result["producer"]);
    }
    fs::write(&path, b"corrupted").unwrap();
    assert_eq!(
        local(&["replay", &id], &[], 4)["error"]["code"],
        "artifact_mismatch"
    );
    fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    {
        let other = dir.join("other");
        fs::write(&other, &saved).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert_eq!(
            local(&["replay", &id], &[], 4)["error"]["code"],
            "storage_denied"
        );
        assert_eq!(
            local(&["save", &id], &bytes, 4)["error"]["code"],
            "artifact_exists"
        );
        assert_eq!(fs::read(&other).unwrap(), saved);
        fs::remove_file(&path).unwrap();
        fs::remove_file(&other).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[path = "cli/windup.rs"]
mod windup;

#[path = "cli/playtest.rs"]
mod playtest;

#[path = "cli/mcp.rs"]
mod mcp;

#[path = "cli/room3.rs"]
mod room3;
#[path = "cli/session.rs"]
mod session;
