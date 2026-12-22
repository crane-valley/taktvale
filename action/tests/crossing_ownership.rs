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
        &["run", "--storage-metres", "1"],
        &["inspect", "unused", "--storage-metres", "3"],
        &[
            "save",
            "0",
            "unused",
            "--storage-metres",
            "1",
            "--storage-metres",
            "2",
        ],
    ] {
        invoke(args, false);
    }
}

#[test]
fn a_partitioned_transfer_can_be_seen_without_the_plan() {
    let root = std::env::temp_dir().join(format!("transfer views {}", std::process::id()));
    let dir = root.to_str().unwrap();
    assert!(!root.exists());
    let saved = invoke(&["save", "57", dir, "--storage-metres", "1"], true);
    let observe = |data: &Value, who: &str, size: &str, radius: &str, ok: bool| {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .args([
                "crossing",
                dir,
                "watch",
                data["storage"]["index_sha256"].as_str().unwrap(),
                who,
                size,
                radius,
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok);
        let view: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(view["ok"], ok);
        view
    };
    let tip = saved["state"]["tip"].as_str().unwrap();
    let step = [
        "advance",
        tip,
        "58",
        dir,
        "--storage-metres",
        "1",
        "--host",
        "dedicated",
        "--workers",
        "1",
    ];
    let moved = invoke(&step, true);
    let retry = invoke(&step, true);
    assert_eq!(retry["state"], moved["state"]);
    assert_eq!(retry["replayed_commit"], true);
    assert_eq!(retry["storage"]["written_pages"], 0);
    assert_eq!(
        retry["storage"]["index_sha256"],
        moved["storage"]["index_sha256"]
    );
    observe(&saved, "1", "2", "0", false);
    let result = observe(&moved, "1", "2", "0", true);
    assert_eq!(result["centre"], serde_json::json!([-31999999, 31999999]));
    assert_eq!(result["read_pages"], 1);
    assert_eq!(
        result["residents"][0],
        moved["state"]["owners"]["residents"][0]
    );
    assert_eq!(result["residents"].as_array().unwrap().len(), 1);
    for (id, size, radius) in [
        ("6", "1", "0"),
        ("0", "1", "0"),
        ("1", "3", "0"),
        ("4", "8", "9"),
    ] {
        observe(&moved, id, size, radius, false);
    }
    invoke(&["inspect", dir], false);
    invoke(&["inspect", dir, "--storage-metres", "2"], false);
    assert_eq!(
        invoke(&["resume", dir, "--storage-metres", "1"], true)["state"],
        invoke(&["run"], true)["state"]
    );
    std::fs::remove_dir_all(&root).unwrap();
}
