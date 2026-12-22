//! File-backed and file-free entry points share canonical recording boundaries.
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};
use taktvale_action::crossing::{
    Action, Host, Live, MAX_BYTES, MAX_EDIT_BYTES, MAX_EXTENSION, MAX_PAIR_BYTES, MAX_TAKE_BYTES,
    MAX_TICKS, MAX_TRANSFER, Mission, Record, SAMPLE, Take, resume,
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

    let m = Mission::read(SAMPLE.as_bytes()).unwrap();
    let mut play = Live::new(&m).unwrap();
    play.guide_to(7).unwrap();
    play.control([Some(Action::Wait), None, None, None])
        .unwrap();
    play.guide_to(35).unwrap();
    let clip = play.capture().unwrap();
    fs::write(project.0.join("plan.json"), clip.to_string()).unwrap();
    let player = run(&["playback", "player", "12"]);
    assert_eq!(player["replay"], play.summary().unwrap());
    assert_eq!(player["traffic"]["local_submissions"], 23);
    let dedicated = run(&["playback", "dedicated", "0"]);
    assert_eq!(dedicated["traffic"]["guest_checks"], 35 * 4);
    assert_eq!(dedicated["replay"], player["replay"]);
    for args in [
        &["playback", "player", "35"][..],
        &["playback", "guest", "0"],
        &["playback", "player"],
        &["playback", "player", "0", "extra"],
        &["run"],
    ] {
        project.call(args, false);
    }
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

fn read(value: &Value) -> std::io::Result<Take> {
    Take::read(&serde_json::to_vec(value)?)
}

#[test]
fn guided_and_live_turns_resume_across_pending_searches() {
    let mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    let mut original = Record::new(&mission).unwrap();
    let mut offline = Live::new(&mission).unwrap();
    for boundary in [0, 7, 12, 35, 180] {
        while original.tick() < boundary {
            let guided = original.advance().unwrap();
            let accepted = offline.control([None; 4]).unwrap();
            assert_eq!(accepted, guided);
        }
        let doc = offline.capture().unwrap();
        let take = read(&doc).unwrap();
        let mut restored = take.resume().unwrap();
        assert_eq!(restored.view().unwrap(), offline.view().unwrap());
        assert_eq!(restored.capture().unwrap(), doc);
        assert_eq!(doc["checkpoint"], original.transfer()["checkpoint"]);
        assert!(take.at(boundary + 1).is_err());
        if boundary == mission.ticks() {
            assert!(restored.guided().is_err());
            assert!(restored.step([Action::Wait; 4]).is_err());
            assert!(restored.connect(Host::Player).is_err());
            assert_eq!(restored.capture().unwrap(), doc);
            break;
        }
        restored.guide_to(180).unwrap();
        assert_eq!(restored.summary().unwrap()["success"], true);
    }
    let mut play = Live::new(&mission).unwrap();
    play.connect(Host::Player).unwrap();
    assert!(play.connect(Host::Dedicated).is_err());
    play.guide_to(7).unwrap();
    play.control([Some(Action::Wait), None, None, None])
        .unwrap();
    play.guide_to(12).unwrap();
    assert_eq!(play.traffic().unwrap().guest_checks, 36);
    assert_eq!(play.view().unwrap().state.supplies.felled_by, Some(2));
    let part = read(&play.capture().unwrap()).unwrap();
    let mut after = part.resume().unwrap();
    after.connect(Host::Dedicated).unwrap();
    assert_eq!(after.tick(), 12);
    after.guide_to(180).unwrap();
    assert_eq!(after.traffic().unwrap().guest_checks, 168 * 4);
    assert_eq!(after.summary().unwrap()["success"], true);
    let take = read(&after.capture().unwrap()).unwrap();
    let mut plan: Value = serde_json::from_str(SAMPLE).unwrap();
    plan["orders"] = json!([]);
    let updated = Mission::read(plan.to_string().as_bytes()).unwrap();
    let (parallel, delta) = take.retake(&updated).unwrap();
    assert_eq!(delta["same_plan"], false);
    assert_eq!(delta["same_replay"], true);
    assert_eq!(parallel.view().unwrap(), after.view().unwrap());
    assert_ne!(
        parallel.summary().unwrap()["trace_sha256"],
        after.summary().unwrap()["trace_sha256"]
    );
    assert_eq!(
        parallel.summary().unwrap()["input_sha256"],
        after.summary().unwrap()["input_sha256"]
    );
    plan["ticks"] = json!(179);
    assert!(
        take.retake(&Mission::read(plan.to_string().as_bytes()).unwrap())
            .is_err()
    );
}

#[test]
fn rejects_tampered_inputs_and_checkpoints_before_playing_any_prefix() {
    let mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    let mut play = Live::new(&mission).unwrap();
    play.guide_to(12).unwrap();
    let take = play.capture().unwrap();
    for (path, value) in [
        ("/inputs/0/0", json!({"wait":null})),
        ("/inputs/0/0", json!(null)),
        ("/inputs/0/0", json!("jump")),
        ("/inputs/0", json!(["wait"])),
        ("/inputs/7/0", json!("wait")),
        ("/inputs", json!([])),
        ("/version", json!(2)),
        ("/checkpoint/state/tick", json!(8)),
        ("/checkpoint/state/pending/slices", json!(4)),
        ("/checkpoint/state/supplies/timber", json!(50)),
        ("/checkpoint/digest", json!([0, 1])),
        ("/crossing/cost", json!(6)),
        ("/crossing/origin", json!([-1, 0])),
    ] {
        let mut bad = take.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(read(&bad).is_err(), "{path}");
    }
    let mut other = take.clone();
    other["untrusted"] = json!("extra");
    assert!(read(&other).is_err());
    let repeated = take.to_string().replacen('{', r#"{"version":1,"#, 1);
    assert!(Take::read(repeated.as_bytes()).is_err());
    assert!(
        read(&json!([
            1,
            take["crossing"],
            take["inputs"],
            take["checkpoint"]
        ]))
        .is_err()
    );
    for steps in [
        json!([]),
        json!([[null, null, null]]),
        json!([[null, null, null, null, null]]),
        json!([[{"wait":null},null,null,null]]),
        json!(vec![[None::<u8>; 4]; MAX_EXTENSION + 1]),
    ] {
        assert!(
            Take::extension(json!({"take":take,"steps":steps}).to_string().as_bytes()).is_err()
        );
    }
    assert!(
        Take::extension(
            json!([take, [[null, null, null, null]]])
                .to_string()
                .as_bytes()
        )
        .is_err()
    );
    assert!(Take::edit(json!([take, take["crossing"]]).to_string().as_bytes()).is_err());
    assert!(Take::read(&vec![b' '; MAX_TAKE_BYTES + 1]).is_err());
    assert!(Take::extension(&vec![b' '; MAX_EDIT_BYTES + 1]).is_err());
    assert!(Take::edit(&vec![b' '; MAX_EDIT_BYTES + 1]).is_err());
}

#[test]
fn full_length_take_fits_and_cannot_be_extended() {
    let mut plan: Value = serde_json::from_str(SAMPLE).unwrap();
    plan["ticks"] = json!(MAX_TICKS);
    let mission = Mission::read(plan.to_string().as_bytes()).unwrap();
    let mut play = Live::new(&mission).unwrap();
    for _ in 0..MAX_TICKS {
        play.step([Action::North; 4]).unwrap();
    }
    let doc = play.capture().unwrap();
    let bytes = serde_json::to_vec(&doc).unwrap();
    assert!(bytes.len() <= MAX_TAKE_BYTES);
    assert_eq!(Take::read(&bytes).unwrap().ticks(), MAX_TICKS);
    assert!(
        Take::extension(
            json!({"take":doc,"steps":[[null,null,null,null]]})
                .to_string()
                .as_bytes()
        )
        .is_err()
    );
}
