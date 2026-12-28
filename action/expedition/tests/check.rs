#[path = "../../tests/standalone/common.rs"]
mod common;
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_taktvale-expedition-check");
const OTHER: &str = "alder-reach";

#[test]
fn prefix_and_complete_replay_match_the_suite() {
    common::sample(
        "emberford",
        &["inspect", "9"],
        9,
        "f2cd504b2730878750d06f92587640c9cfdfc91f0aa605cfded23b54d51038a4",
        "0e279571ca82d70db48abe3df40c030df84feb8c63178610d3ad9529effca82c",
    );
    common::sample(
        "emberford",
        &["check"],
        3518,
        "576521525ace057fd266f73a4431007771cb6953e6469c7862e1d5d2bd47b84b",
        "886af01e9d3041c658ac0a953f2fd1eceff8546f69287eaae87d4ff2d7efd457",
    );
}

#[test]
fn reports_the_first_changed_input() {
    let mut mission: Value =
        serde_json::from_str(include_str!("../../examples/emberford.json")).unwrap();
    mission["ticks"] = json!(100);
    let mut pair = json!({"version":1,"game":"emberford","observed":{"mission":mission},"expected":{"mission":mission}});
    pair["observed"]["mission"]["controls"] =
        json!([{"tick":4,"ticks":1,"slot":0,"input":{"x":0,"z":0,"button":"use"}}]);
    let first = &common::run(&["inspect", "5"], pair.to_string().as_bytes(), 3)["comparison"]["first_difference"];
    assert_eq!(first["boundary"], 5);
    assert_eq!(first["path"], "/0/button");
}
