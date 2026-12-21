//! File-backed and file-free entry points share canonical recording boundaries.
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};
use taktvale_action::crossing::{
    MAX_BYTES, MAX_PAIR_BYTES, MAX_TRANSFER, Mission, Record, SAMPLE, resume,
};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("timber-crossing-cli-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("plan.json"), SAMPLE).unwrap();
        Self(root)
    }
    fn call(&self, args: &[&str], ok: bool) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .current_dir(&self.0)
            .args(["crossing", "plan.json"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "{args:?} {output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["version"], 1);
        if !ok {
            assert_eq!(value["ok"], false);
            assert_eq!(value["error"], "crossing");
        }
        value
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn guest_and_disk_commands_match_the_same_recording() {
    let project = Project::new();
    let run = |args: &[&str]| project.call(args, true);
    let full = run(&["run"]);
    assert_eq!(full["success"], true);
    assert_eq!(run(&["compare", "plan.json"])["same_plan"], true);
    let end = run(&["trace", "177", "3"]);
    assert_eq!(end["turns"][2]["frame"]["after"], full["state"]);
    assert_eq!(end["after"], full);
    let a = run(&["save", "12", "world"]);
    let save = project.0.join("world/crossing.json");
    let data = fs::read(&save).unwrap();
    assert_eq!(a["state"]["tick"], 12);
    assert_eq!(a["complete"], false);
    assert_eq!(a["state"]["pending"]["slices"], 5);
    assert_eq!(run(&["trace", "7", "5"])["after"], a);
    for args in [
        &["trace", "0", "129"][..],
        &["trace", "180", "1"],
        &["trace", "1", "0"],
        &["advance", "12", "world"],
        &["save", "35", "world"],
        &["lab", "listen"],
        &["lab", "player", "world", "ignored"],
        &["advance", "35", "missing"],
    ] {
        project.call(args, false);
    }
    assert_eq!(fs::read(&save).unwrap(), data);
    assert_eq!(run(&["resume", "world"]), full);
    let player = run(&["lab", "player", "world"]);
    assert_eq!(player["traffic"]["local_submissions"], 168);
    assert_eq!(player["replay"], full);
    assert_eq!(fs::read(&save).unwrap(), data);
    let b = run(&["advance", "35", "world"]);
    assert_eq!(b["state"]["tick"], 35);
    assert_eq!(b["state"]["pending"]["slices"], 2);
    let dedicated = run(&["lab", "dedicated", "world"]);
    assert_eq!(dedicated["traffic"]["guest_checks"], 145 * 4);
    assert_eq!(dedicated["replay"], full);
    assert_eq!(run(&["advance", "180", "world"]), full);
    assert_eq!(run(&["resume", "world"]), full);
    project.call(&["lab", "player", "world"], false);
    let mut m: Value = serde_json::from_str(SAMPLE).unwrap();
    m["world"] = json!(43);
    fs::write(project.0.join("plan.json"), m.to_string()).unwrap();
    project.call(&["resume", "world"], false);
}

#[test]
fn named_fields_and_typed_values_are_required_even_in_nested_documents() {
    let sample: Value = serde_json::from_str(SAMPLE).unwrap();
    let standard = Mission::read(SAMPLE.as_bytes()).unwrap();
    let mut record = Record::new(&standard).unwrap();
    record.advance_to(35).unwrap();
    let save = record.transfer();
    let checked = |value: &Value| resume(&serde_json::to_vec(value).unwrap());
    record.advance_to(standard.ticks()).unwrap();
    assert_eq!(checked(&save).unwrap(), record.summary());
    assert!(checked(&json!([save["crossing"], save["checkpoint"]])).is_err());
    let mut bad = save.clone();
    bad["checkpoint"]["state"]["pending"]["slices"] = json!(1);
    assert!(checked(&bad).is_err());
    let pair = |value: &Value| Mission::pair(&serde_json::to_vec(value).unwrap());
    assert!(pair(&json!([sample, sample])).is_err());
    assert!(pair(&json!({"expected":sample,"observed":sample,"extra":0})).is_err());
    for (field, wrong) in [
        ("origin", json!([-1, 0])),
        ("budget", json!([2, 192, 192, 48])),
        ("world", json!(0)),
        ("orders", json!([[3, 1, "build", 1]])),
        ("extent", json!([9, 1])),
        ("ticks", json!(1.5)),
    ] {
        let mut other = sample.clone();
        other[field] = wrong;
        assert!(
            Mission::read(&serde_json::to_vec(&other).unwrap()).is_err(),
            "{field}"
        );
        assert!(
            pair(&json!({"expected":sample,"observed":other})).is_err(),
            "{field}"
        );
        let mut altered = save.clone();
        altered["crossing"][field] = other[field].clone();
        assert!(checked(&altered).is_err(), "{field}");
    }
    let repeated = SAMPLE.replacen('{', r#"{"world":42,"#, 1);
    assert!(Mission::read(repeated.as_bytes()).is_err());
    let padded = |mut data: String, limit: usize| {
        assert!(data.len() < limit);
        data.push_str(&" ".repeat(limit + 1 - data.len()));
        data.into_bytes()
    };
    assert!(Mission::read(&padded(sample.to_string(), MAX_BYTES)).is_err());
    assert!(
        Mission::pair(&padded(
            json!({"expected":sample,"observed":sample}).to_string(),
            MAX_PAIR_BYTES
        ))
        .is_err()
    );
    assert!(resume(&padded(save.to_string(), MAX_TRANSFER)).is_err());
}
