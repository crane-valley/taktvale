use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub fn run(args: &[&str], bytes: &[u8], code: i32) -> Value {
    let mut child = Command::new(super::PROGRAM)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let out = child.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(code), "{reply}");
    assert_eq!(reply["api"], 1);
    reply
}

#[test]
fn accepts_only_one_project_and_read_only_operations() {
    for op in ["write", "recover", "capture", "schema"] {
        let result = run(&[op], &[], 2);
        assert_eq!(result["status"], "invalid");
    }
    let other = json!({"game":super::OTHER,"observed":{"sample":true},"version":1});
    assert_eq!(
        run(&["check"], other.to_string().as_bytes(), 2)["error"]["code"],
        "unsupported_game"
    );
    for input in [
        br#"{"version":1,"version":1}"#.as_slice(),
        br#"{"version":1,"observed":{"sample":true,"sample":true}}"#,
        br#"{"version":1,"from":0}"#,
    ] {
        assert_eq!(
            run(&["check"], input, 2)["error"]["code"],
            "invalid_project_request"
        );
    }
    let big = vec![b' '; 566_529];
    assert_eq!(run(&["check"], &big, 2)["error"]["code"], "input_limit");
}

pub fn sample(game: &str, args: &[&str], boundary: u32, state: &str, trace: &str) {
    let doc = json!({"game":game,"version":1,"observed":{"sample":true}});
    let reply = run(args, doc.to_string().as_bytes(), 0);
    let end = &reply["observed"];
    assert_eq!(end["position"]["boundary"], boundary);
    assert_eq!(end["state"], state);
    assert_eq!(end["trace"], trace);
    let mut pair = doc;
    pair["expected"] = pair["observed"].clone();
    let checked = run(args, pair.to_string().as_bytes(), 0);
    assert_eq!(checked["observed"], *end);
    assert!(checked["comparison"]["first_difference"].is_null());
}
