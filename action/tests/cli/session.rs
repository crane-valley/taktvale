use super::*;

fn script() -> Value {
    serde_json::from_str(include_str!("../../examples/session.json")).unwrap()
}

#[test]
fn offline_delivery_reproduces_the_uninterrupted_trace() {
    let result = invoke(&["session", "--sample"], &[], 0);
    assert_eq!(result["replay_match"], true);
    assert_eq!(result["trace"], golden());
    assert_eq!(
        result["receipts"],
        json!([
            "queued",
            "queued",
            "queued",
            "duplicate",
            "disconnected",
            "reconnected",
            "stale_connection",
            "queued",
            "late",
            "queued",
            "conflict"
        ])
    );
    assert_eq!(result["decisions"][4][0]["decision"], "conflict");
    assert_eq!(result["decisions"][2][0]["connection"], 2);
    assert_eq!(
        invoke(&["run"], result["scenario"].to_string().as_bytes(), 0),
        result["trace"]
    );
    for (i, tick) in [3, 6].into_iter().enumerate() {
        let cp = invoke(&["checkpoint", &tick.to_string(), "--sample"], &[], 0);
        assert_eq!(result["snapshots"][i]["state"], cp["checkpoint"]["state"]);
    }
    let mut reordered = script();
    reordered["deliveries"].as_array_mut().unwrap()[..4].reverse();
    let other = invoke(&["session"], reordered.to_string().as_bytes(), 0);
    assert_eq!(result["trace"], other["trace"]);
    assert_eq!(result["decisions"], other["decisions"]);
}

#[test]
fn invalid_or_ambiguous_scripts_fail_closed() {
    let mut v = script();
    v["deliveries"][0]["at"] = json!(5);
    assert_eq!(
        invoke(&["session"], v.to_string().as_bytes(), 2)["error"]["code"],
        "invalid_schedule"
    );
    let mut v = script();
    v["scenario"]["commands"] = sample()["commands"].take();
    assert_eq!(
        invoke(&["session"], v.to_string().as_bytes(), 2)["error"]["field"],
        "scenario"
    );
    let mut v = script();
    v["deliveries"][0]["delivery"]["operation"]["x"] = json!(1);
    assert_eq!(
        invoke(&["session"], v.to_string().as_bytes(), 2)["error"]["code"],
        "invalid_session"
    );
    let mut v = script();
    v["deliveries"] = json!([]);
    let failed = invoke(&["session"], v.to_string().as_bytes(), 3);
    assert_eq!(failed["replay_match"], true);
    assert_eq!(failed["trace"]["status"], "failed");
}

#[test]
fn bounded_arrivals_charge_only_the_sending_player() {
    let mut v = script();
    let attack = v["deliveries"][0].clone();
    let mut burst = vec![attack; 255];
    burst.push(v["deliveries"][2].clone());
    v["deliveries"] = json!(burst);
    let data = v.to_string();
    let reply = invoke(&["session"], data.as_bytes(), 3);
    assert_eq!(reply["receipts"][4], "rate_limited");
    assert_eq!(reply["receipts"][255], "queued");
    assert_eq!(reply["decisions"][0][0]["decision"]["accepted"], "dodge");
    let extra = v["deliveries"][0].clone();
    v["deliveries"].as_array_mut().unwrap().push(extra);
    assert_eq!(
        invoke(&["session"], v.to_string().as_bytes(), 2)["error"]["code"],
        "invalid_schedule"
    );
}
