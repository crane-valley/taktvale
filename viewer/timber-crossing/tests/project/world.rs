use super::{Scratch, read};
use serde_json::json;
use std::fs;
use taktvale_action::crossing::{Action, Take};

#[test]
fn move_a_pinned_save_recover_a_retry_and_keep_future_turns_private_to_the_recording() {
    let lab = Scratch::new("field transfer");
    let old = lab.run(&["world", "save", "57", "Camp"], 0);
    let tip = old["storage"]["tip"].as_str().unwrap();
    let first = old["storage"]["index_sha256"].as_str().unwrap();
    lab.run(&["probe", "58", "--world", "Camp"], 2);
    lab.run(&["handoff", "57", "--world", "Camp"], 2);
    let watch = lab.run(&["world", "watch", "Camp", first, "1", "2", "0"], 0);
    assert_eq!(watch["boundary"], 57);
    assert_eq!(watch["read_pages"], 1);
    let advance = ["world", "advance", tip, "58", "Camp"];
    let next = lab.run(&advance, 0);
    assert_eq!(next["replayed_commit"], false);
    let retry = lab.run(&advance, 0);
    assert_eq!(retry["replayed_commit"], true);
    assert_eq!(next["state"], retry["state"]);
    lab.run(&["world", "watch", "Camp", first, "1", "2", "0"], 2);
    lab.run(&["world", "advance", tip, "59", "Camp"], 2);
    fs::rename(lab.0.join("Camp"), lab.0.join("Other camp")).unwrap();
    let again = lab.run(&["world", "inspect", "Other camp"], 0);
    assert_eq!(again["state"], next["state"]);
    let exported = lab.run(&["world", "export", "Other camp", "tip.json"], 0);
    assert_eq!(exported["storage"], again["storage"]);
    let mut probe = lab.run(
        &[
            "probe",
            "58",
            "--world",
            "Other camp",
            "--save",
            "probe.json",
        ],
        0,
    );
    probe.as_object_mut().unwrap().remove("saved");
    assert_eq!(
        fs::read(lab.0.join("tip.json")).unwrap(),
        fs::read(lab.0.join("probe.json")).unwrap()
    );
    assert_eq!(
        probe,
        lab.run(
            &[
                "probe",
                "58",
                "--take",
                "tip.json",
                "--scene",
                "Other camp/scene.json"
            ],
            0
        )
    );
    assert_eq!(probe["session"]["replay"], again["state"]["crossing"]);
    let map = lab.run(
        &[
            "handoff",
            "57",
            "--world",
            "Other camp",
            "--svg",
            "turn.svg",
        ],
        0,
    );
    assert_eq!(map["moved"], json!([1, 3]));
    assert_eq!(map["index"]["next"], json!(null));
    assert_eq!(
        map["crossing_trace"],
        probe["session"]["replay"]["trace_sha256"]
    );
    assert_eq!(
        lab.run(&["audit", "--world", "Other camp"], 5),
        lab.run(&["audit", "--take", "tip.json"], 5)
    );
}

#[test]
fn branch_manual_inputs_only_from_an_exact_parent_and_preserve_both_worlds() {
    let lab = Scratch::new("field fork");
    let parent = lab.run(&["world", "save", "58", "Camp", "--storage-metres", "4"], 0);
    let tip = parent["state"]["tip"].as_str().unwrap();
    lab.run(&["world", "export", "Camp", "start.json"], 0);
    let take = Take::read(&fs::read(lab.0.join("start.json")).unwrap()).unwrap();
    let change = |at, file: &str| {
        let mut live = take.at(at).unwrap();
        let mut row = live.guided().unwrap();
        row[0] = if row[0] == Action::Wait {
            Action::East
        } else {
            Action::Wait
        };
        live.step(row).unwrap();
        live.guide_to(90).unwrap();
        fs::write(
            lab.0.join(file),
            serde_json::to_vec(&live.capture().unwrap()).unwrap(),
        )
        .unwrap();
        live.summary().unwrap()
    };
    change(0, "changed.json");
    let expected = change(58, "branch.json");
    lab.run(&["probe", "90", "--hearth", "--save", "unrelated.json"], 0);
    lab.run(&["probe", "57", "--cedar", "--save", "short.json"], 0);
    for input in ["start.json", "short.json", "changed.json", "unrelated.json"] {
        lab.run(&["world", "fork", tip, "Camp", input, "Other"], 2);
        assert!(!lab.0.join("Other").exists());
    }
    lab.run(
        &[
            "world",
            "fork",
            &"0".repeat(64),
            "Camp",
            "branch.json",
            "Other",
        ],
        2,
    );
    let fork = lab.run(&["world", "fork", tip, "Camp", "branch.json", "Other"], 0);
    assert_eq!(fork["forked_from"]["tip"], tip);
    assert_eq!(fork["state"]["crossing"], expected);
    assert_eq!(fork["storage"]["storage_metres"], 4);
    assert_ne!(fork["state"]["source"], parent["state"]["source"]);
    assert_eq!(
        lab.run(&["world", "inspect", "Camp"], 0)["state"],
        parent["state"]
    );
    let branch = fork["state"]["tip"].as_str().unwrap();
    lab.run(&["world", "advance", branch, "91", "Other"], 2);
    let guided = lab.run(&["world", "advance", tip, "90", "Camp"], 0);
    assert_ne!(
        guided["state"]["crossing"]["trace_sha256"],
        expected["trace_sha256"]
    );
    assert_eq!(
        lab.run(&["world", "inspect", "Other"], 0)["state"],
        fork["state"]
    );
    lab.run(&["world", "fork", tip, "Camp", "branch.json", "Old"], 2);
    assert!(!lab.0.join("Old").exists());
}

#[test]
fn reject_invalid_settings_ambiguous_outputs_and_substituted_inputs() {
    let lab = Scratch::new("field guards");
    for options in [
        &["--storage-metres", "3"][..],
        &["--size", "hd"],
        &["--seat", "1"],
        &["--resume"],
        &["--storage-metres", "0"],
    ] {
        let mut args = vec!["world", "save", "58", "Camp"];
        args.extend_from_slice(options);
        lab.run(&args, 2);
        assert!(!lab.0.join("Camp").exists());
    }
    let ok = lab.run(&["world", "save", "58", "Camp", "--cedar"], 0);
    let watch = [
        "world",
        "watch",
        "Camp",
        ok["storage"]["index_sha256"].as_str().unwrap(),
        "1",
        "2",
        "0",
    ];
    let inspect = ["world", "inspect", "Camp"];
    for args in [
        &["world", "save", "58", "Camp"][..],
        &["world", "save", "58", "Bad", "--world", "Camp"],
        &["world", "export", "Camp", "Camp/Extra.json"],
        &[
            "probe",
            "58",
            "--world",
            "Camp",
            "--save",
            "Camp/state/temp.json",
        ],
        &["survey", "58", "--world", "Camp", "--svg", "Camp/turn.svg"],
        &["probe", "1", "--world", "Camp", "--cedar"],
        &[
            "handoff",
            "57",
            "--world",
            "Camp",
            "--placement",
            "Camp/placement.json",
        ],
        &[
            "handoff",
            "57",
            "--placement",
            "Camp/placement.json",
            "--world",
            "Camp",
        ],
    ] {
        lab.run(args, 2);
    }
    lab.run(&["world", "export", "Camp", "safe.json"], 0);
    let original = fs::read(lab.0.join("safe.json")).unwrap();
    lab.run(&["world", "export", "Camp", "safe.json"], 2);
    assert_eq!(fs::read(lab.0.join("safe.json")).unwrap(), original);
    let marker = lab.0.join("Camp/world.json");
    let header = fs::read(&marker).unwrap();
    fs::remove_file(&marker).unwrap();
    lab.run(&watch, 2);
    lab.run(&inspect, 2);
    fs::write(&marker, br#"{"version":1,"storage_metres":2}"#).unwrap();
    lab.run(&watch, 2);
    lab.run(&inspect, 2);
    fs::write(&marker, header).unwrap();
    let placement = lab.0.join("Camp/placement.json");
    let before = fs::read(&placement).unwrap();
    let mut value = read(&placement);
    value["first_tick"] = json!("17");
    fs::write(&placement, serde_json::to_vec(&value).unwrap()).unwrap();
    lab.run(&inspect, 2);
    fs::write(&placement, before).unwrap();
    let path = lab.0.join("Camp/recording.json");
    fs::write(&path, original).unwrap();
    lab.run(&inspect, 2);
    fs::write(&path, taktvale_action::crossing::CEDAR).unwrap();
    lab.run(&inspect, 2);
    lab.run(&watch, 0);
}
