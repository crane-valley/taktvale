use super::*;
use crate::crossing::{FROSTBANK as START, HEARTH, MAX_TICKS, SAMPLE};

fn check(plan: &Value) -> Value {
    Mission::read(&serde_json::to_vec(plan).unwrap())
        .unwrap()
        .audit()
        .unwrap()
}

#[test]
fn a_deadline_can_expire_without_a_failed_search() {
    assert_eq!(moves([-384, 0, 0], [1, 0, -1]), 3);
    assert_eq!(moves([1, 0, -1], [1, 0, -1]), 0);
    let mut plan: Value = serde_json::from_str(START).unwrap();
    let ok = check(&plan);
    let travel = &ok["audit"]["travel"];
    assert_eq!(travel["remaining_xz"], json!([0, 0]));
    assert_eq!(travel["minimum_moves"], 0);
    assert_eq!(travel["turns_left"], 0);
    assert!(travel["first_too_late_boundary"].is_null());
    plan["ticks"] = json!(1);
    plan["orders"] = json!([]);
    plan["survival"]["cold_from"] = json!(0);
    let short = check(&plan);
    let travel = &short["audit"]["travel"];
    assert!(short["audit"]["last_route_issue"].is_null());
    assert_eq!(travel["goal"], plan["goal"]);
    assert_eq!(travel["first_too_late_boundary"], 0);
    assert_eq!(travel["remaining_xz"], json!([-4096, 32768]));
    assert_eq!(travel["minimum_moves"], 97);
    plan["ticks"] = json!(97);
    let late = check(&plan);
    let first = late["audit"]["travel"]["first_too_late_boundary"]
        .as_u64()
        .unwrap();
    assert_eq!(first, 1);
}

#[test]
fn a_recovered_meter_cannot_erase_the_first_loss() {
    let mut plan: Value = serde_json::from_str(START).unwrap();
    let full = check(&plan);
    assert_eq!(full["success"], true);
    assert_eq!(full["audit"]["unmet"], json!([]));
    assert_eq!(full["audit"]["exposures"], json!([]));
    assert_eq!(full["state"]["fire"]["warmth"], json!([3, 3, 3, 3]));
    assert!(full["audit"]["first_arrival_boundary"].is_u64());
    plan["orders"][7]["tick"] = json!(134);
    assert_eq!(check(&plan)["success"], true);
    plan["orders"][7]["tick"] = json!(135);
    let late = check(&plan);
    assert_eq!(late["state"]["fire"]["warmth"], json!([4, 4, 4, 4]));
    assert_eq!(late["complete"], true);
    assert_eq!(late["success"], false);
    assert_eq!(late["audit"]["unmet"], json!(["warmth"]));
    assert_eq!(late["audit"]["exposures"].as_array().unwrap().len(), 4);
    for seat in 1..=4 {
        let cold = &late["audit"]["exposures"][seat - 1];
        assert_eq!(cold["seat"], seat);
        assert_eq!(cold["tick"], 134);
        assert_eq!(cold["boundary"], 135);
        assert_eq!(cold["lit"], false);
        assert_eq!(cold["in_radius"], true);
        assert_eq!(cold["last_fuel"]["tick"], 30);
        assert_eq!(cold["last_tend"]["tick"], 30);
    }
}

#[test]
fn failed_tend_and_exposure_are_distinct_events() {
    let mut value: Value = serde_json::from_str(START).unwrap();
    let success = check(&value);
    value["cost"] = json!(6);
    let failed = check(&value);
    assert_eq!(failed["success"], false);
    assert_eq!(failed["input_sha256"], success["input_sha256"]);
    assert_ne!(failed["trace_sha256"], success["trace_sha256"]);
    let loss = &failed["audit"]["exposures"][0];
    assert_eq!(loss["tick"], 134);
    assert_eq!(
        loss["last_tend"],
        json!({"result":"missing_timber","seat":4,"tick":106,"timber_before":0})
    );
    assert_eq!(loss["last_fuel"]["tick"], 30);
    value["cost"] = json!(5);
    value["survival"]["radius"] = json!(1);
    let outside = check(&value);
    let loss = &outside["audit"]["exposures"][0];
    assert_eq!(loss["lit"], true);
    assert_eq!(loss["in_radius"], false);
}

#[test]
fn later_attempts_observe_the_first_fuel_debit_on_the_same_turn() {
    let mut plan: Value = serde_json::from_str(HEARTH).unwrap();
    plan["survival"]["fuel_ticks"] = json!(5);
    let report = check(&plan);
    let first = &report["audit"]["exposures"][0];
    assert_eq!(
        first["last_fuel"],
        json!({"tick":34,"seat":3,"timber_before":2,"result":"tended"})
    );
    assert_eq!(
        first["last_tend"],
        json!({"tick":34,"seat":4,"timber_before":1,"result":"already_lit"})
    );
}

#[test]
fn a_completed_guide_can_include_rejected_actions() {
    let report = Mission::read(HEARTH.as_bytes()).unwrap().audit().unwrap();
    assert_eq!(report["success"], true);
    let commands = report["audit"]["commands"].as_array().unwrap();
    assert!(commands.iter().any(|v| v["result"] == "claimed"));
    assert!(commands.iter().any(|v| v["result"] == "already_lit"));
    let m = Mission::read(SAMPLE.as_bytes()).unwrap();
    let mut live = Live::new(&m).unwrap();
    let capture = |l: &Live<'_>| {
        Take::read(&serde_json::to_vec(&l.capture().unwrap()).unwrap())
            .unwrap()
            .audit()
            .unwrap()
    };
    let empty = capture(&live);
    assert_eq!(empty["audit"]["checked"], 0);
    assert_eq!(empty["audit"]["commands"], json!([]));
    assert_eq!(empty["audit"]["unmet"], json!(["fell", "build", "arrival"]));
    live.guide_to(m.ticks()).unwrap();
    let actual = capture(&live);
    let mut guide = m.audit().unwrap();
    guide["audit"]["source"] = json!("take");
    assert_eq!(actual, guide);
}

#[test]
fn maximum_length_manual_play_keeps_counts_instead_of_full_frames() {
    let mut plan: Value = serde_json::from_str(SAMPLE).unwrap();
    plan["ticks"] = json!(MAX_TICKS);
    let m = Mission::read(&serde_json::to_vec(&plan).unwrap()).unwrap();
    let mut l = Live::new(&m).unwrap();
    for _ in 0..MAX_TICKS {
        l.step([Action::Build; 4]).unwrap();
    }
    let take = Take::read(&serde_json::to_vec(&l.capture().unwrap()).unwrap()).unwrap();
    let report = take.audit().unwrap();
    let commands = report["audit"]["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 4);
    for g in commands {
        assert_eq!(g["count"], MAX_TICKS);
        assert_eq!(g["first_tick"], 0);
        assert_eq!(g["last_tick"], MAX_TICKS - 1);
    }
    assert!(serde_json::to_vec(&report).unwrap().len() < 4096);
}
