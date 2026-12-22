//! Compare the public command with fixed crossing and ownership fixtures.
use serde_json::Value;
use std::process::Command;

fn invoke(args: &[&str], ok: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "crossing",
            "examples/cedar-run.json",
            "owners",
            "examples/cedar-ownership.json",
        ])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.success(), ok, "{args:?} {output:?}");
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["version"], 1);
    assert_eq!(response["ok"], ok);
    if !ok {
        assert_eq!(response["error"], "crossing");
        assert!(response.get("state").is_none());
    }
    response
}

#[test]
fn each_host_confirms_the_same_two_loaded_transfers() {
    let guide = invoke(&["run"], true);
    let state = &guide["state"];
    assert_eq!(
        state["tip"],
        "0471eb0cbae38bbae5f8964954217873745fbb7a3f88a054a1d7ffe7e3843d5f"
    );
    assert_eq!(
        state["crossing"]["trace_sha256"],
        "57435b54c4ca3609c9cd7e8d162c8aff89c224f8ab4dbe2c9e90a02b458b41dd"
    );
    assert_eq!(state["owners"]["transfers"], 13);
    assert_eq!(state["owners"]["loaded_transfers"], 2);
    let baseline = invoke(&["trace", "57", "1"], true);
    let turn = &baseline["turns"][0];
    assert_eq!(turn["world_tick"], "9007199254741048");
    assert_eq!(turn["previous"], baseline["before"]["tip"]);
    assert_eq!(turn["transaction"], baseline["state"]["tip"]);
    for (host, mode, count) in [("player", "reverse", 3), ("dedicated", "late", 4)] {
        let result = invoke(
            &[
                "trace",
                "57",
                "1",
                "--workers",
                "2",
                "--delivery",
                mode,
                "--host",
                host,
            ],
            true,
        );
        assert_eq!(result["traffic"]["guest_checks"], count);
        for field in ["before", "turns", "state"] {
            assert_eq!(result[field], baseline[field], "{host} {field}");
        }
    }
}

#[test]
fn invalid_ranges_roles_and_schedules_fail_closed() {
    for args in [
        &["trace", "248", "1"][..],
        &["trace", "0", "65"],
        &["run", "--workers", "5"],
        &["run", "--workers", "0", "--workers", "1"],
        &["run", "--delivery", "lost"],
        &["run", "--host", "guest"],
        &["run", "--delivery"],
        &["run", "trailing"],
    ] {
        invoke(args, false);
    }
}
