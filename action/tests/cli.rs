use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const SAMPLE: &[u8] = include_bytes!("../examples/crossfire.json");
const TRACE: &[u8] = include_bytes!("crossfire.trace.json");

fn invoke(args: &[&str], input: &[u8], code: i32) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_taktvale"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stderr.is_empty());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["api"], 1);
    assert_eq!(
        result["status"],
        match code {
            0 => "ok",
            2 => "invalid",
            3 => "failed",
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
