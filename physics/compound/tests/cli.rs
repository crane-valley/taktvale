use serde_json::Value;
use std::process::Command;

fn invoke(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_taktvale-compound"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn client_free_examples_work_from_the_cli() {
    let asset = "examples/ashwing.physics.json";
    let checked = invoke(&["validate", asset]);
    assert!(checked.status.success());
    let summary: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(summary["shapes"], 20);
    for path in ["examples/standing.json", "examples/lowered.json"] {
        let data = invoke(&["inspect", asset, path]);
        assert!(data.status.success());
        let report: Value = serde_json::from_slice(&data.stdout).unwrap();
        assert_eq!(report["rays"][0]["trace"]["first_block"], 0);
        assert_eq!(report["walks"].as_array().unwrap().len(), 6);
        let preview = invoke(&["preview", asset, path]);
        assert!(preview.status.success());
        let html = String::from_utf8(preview.stdout).unwrap();
        assert!(!html.contains("@DATA@"));
        let payload = html
            .split_once(r#"<script id="data" type="application/json">"#)
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        assert_eq!(serde_json::from_str::<Value>(payload).unwrap(), report);
    }
    let track = invoke(&["inspect", asset, "examples/whip.json"]);
    let report: Value = serde_json::from_slice(&track.stdout).unwrap();
    assert_eq!(report["probes"][0]["crossings"][0]["evidence"], "sample");
    assert_eq!(
        report["probes"][1]["crossings"].as_array().unwrap().len(),
        0
    );
}

#[test]
fn invalid_command_or_document_only_emits_an_error() {
    let asset = "examples/ashwing.physics.json";
    for args in [
        vec!["unknown"],
        vec!["validate", "examples/standing.json"],
        vec!["inspect", asset, asset],
        vec!["preview", asset, "examples/whip.json"],
        vec!["validate", "examples/absent.json"],
    ] {
        let out = invoke(&args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let err: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert!(err["error"].is_string());
    }
}
