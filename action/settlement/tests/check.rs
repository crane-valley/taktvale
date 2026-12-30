#[path = "../../tests/standalone/common.rs"]
mod common;
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_taktvale-settlement-check");
const OTHER: &str = "emberford";

#[cfg(unix)]
#[test]
fn non_utf8_arguments_report_usage() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, process::Command};
    let reply = Command::new(PROGRAM)
        .arg("inspect")
        .arg(OsStr::from_bytes(&[0xff]))
        .output()
        .unwrap();
    assert_eq!(reply.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&reply.stdout).unwrap();
    assert_eq!(error["error"]["code"], "usage");
    assert_eq!(error["usage"], "check | inspect BOUNDARY");
}

#[test]
fn prefix_and_complete_replay_match_the_suite() {
    common::sample(
        "alder-reach",
        &["inspect", "9"],
        9,
        "d2f1acdee71dc4126bfb8cf5c8c80a6fe306364d8f2490a7080fcf42ebaebb75",
        "bcc6328dcc02f2838c92f5b2bb7f756367fcc924f7b4ca5fce3457bec93f5c23",
    );
    common::sample(
        "alder-reach",
        &["check"],
        64,
        "08f60fe3e2f124824b28ae567f34e7a4861a8e9c70c2b9cd76dd5dedb678154a",
        "05e39570540e8723d5b4a9c141c276e3753689cc242cc901e2ecb06f12355ffd",
    );
}

#[test]
fn reports_the_first_changed_input() {
    let mut plan: Value =
        serde_json::from_str(include_str!("../../examples/alder-reach.json")).unwrap();
    plan["inputs"] = json!([{"advance":2},{"advance":1},{"advance":3}]);
    let mut pair =
        json!({"version":1,"game":"alder-reach","observed":{"plan":plan},"expected":{"plan":plan}});
    pair["observed"]["plan"]["inputs"][1]["advance"] = json!(2);
    let first =
        &common::run(&["check"], pair.to_string().as_bytes(), 3)["comparison"]["first_difference"];
    assert_eq!(first["boundary"], 2);
    assert_eq!(first["path"], "/advance");
}
