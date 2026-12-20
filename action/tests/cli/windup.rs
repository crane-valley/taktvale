use super::{Command, Stdio, Value, Write, compare, golden, invoke, invoke_in, json, sample};
use std::{fs, path::PathBuf};

struct Project(PathBuf);

impl Project {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("taktvale-{label}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn call(&self, args: &[&str], code: i32) -> Value {
        let mut command = vec!["windup"];
        command.extend_from_slice(args);
        invoke_in(&command, &[], code, Some(&self.0))
    }
    fn apply(&self, preview: &Value, code: i32) -> Value {
        invoke_in(
            &["windup", "apply", preview["id"].as_str().unwrap()],
            preview.to_string().as_bytes(),
            code,
            Some(&self.0),
        )
    }
    fn finish(self, count: usize) {
        for i in 1..=count {
            fs::remove_file(self.0.join(format!("taktvale-windup-{i:02}.json"))).unwrap();
        }
        fs::remove_dir(self.0).unwrap();
    }
}

#[test]
fn versioned_windup_preserves_the_control_and_replays_both_directions() {
    let project = Project::new("versions");
    let original = project.call(&["show"], 0);
    let base = original["version"].as_str().unwrap();
    assert_eq!(original["scenario"], sample());
    let preview = project.call(&["preview", "author", "2"], 0);
    assert_eq!(preview["change"]["actor"], "author");
    assert_eq!(preview["change"]["before"], base);
    assert_eq!(preview["change"]["enemy"], json!([2, 1]));
    assert_eq!(fs::read_dir(&project.0).unwrap().count(), 0);
    let commit = project.apply(&preview, 0);
    let version = commit["version"].as_str().unwrap();
    assert_eq!(version, preview["change"]["after"]);
    assert_ne!(base, version);
    let edited = project.call(&["run"], 3);
    assert_eq!(edited["goals"][0]["observed"], 6);
    let state = project.call(&["show"], 0);
    let scenario = state["scenario"].to_string();
    assert_eq!(invoke(&["run"], scenario.as_bytes(), 3), edited);
    assert_eq!(
        invoke(&["reduce"], scenario.as_bytes(), 0)["artifact"]["reduced"]["content"],
        edited["content"]
    );
    assert_eq!(project.call(&["run", base], 0), golden());
    assert_eq!(
        invoke_in(&["run", "--sample"], &[], 0, Some(&project.0)),
        golden()
    );
    let diff = compare(&golden(), &edited, 3);
    assert_eq!(diff["classification"], "content_changed");
    assert_eq!(diff["first"]["input"], Value::Null);
    assert_eq!(diff["first"]["event"]["tick"], 1);
    assert_eq!(diff["first"]["state"]["tick"], 1);
    let undo = project.call(
        &["undo", "reviewer", commit["revision"].as_str().unwrap()],
        0,
    );
    assert_eq!(undo["change"]["from"], 2);
    assert_eq!(undo["change"]["to"], 1);
    assert_eq!(project.call(&["show"], 0), state);
    let restored = project.apply(&undo, 0);
    assert_eq!(restored["version"], base);
    assert_ne!(restored["revision"], original["revision"]);
    assert_eq!(project.call(&["run"], 0), golden());
    assert_eq!(project.call(&["run", version], 3), edited);
    assert_eq!(
        project.apply(&preview, 4)["error"]["code"],
        "revision_conflict"
    );
    assert_eq!(project.apply(&undo, 4)["error"]["code"], "stale_undo");
    project.finish(2);
}

#[test]
fn changed_preview_and_stale_undo_cannot_publish() {
    let project = Project::new("conflicts");
    let first = project.call(&["preview", "a", "2"], 0);
    for key in ["to", "actor", "dependencies", "after"] {
        let mut bad = first.clone();
        bad["change"][key] = if key == "to" {
            json!(3)
        } else {
            json!("changed")
        };
        let code = if key == "dependencies" {
            "revision_conflict"
        } else {
            "preview_mismatch"
        };
        assert_eq!(project.apply(&bad, 4)["error"]["code"], code);
    }
    assert_eq!(fs::read_dir(&project.0).unwrap().count(), 0);
    project.apply(&first, 0);
    let rev = first["id"].as_str().unwrap();
    let undo = project.call(&["undo", "a", rev], 0);
    let second = project.call(&["preview", "b", "3"], 0);
    project.apply(&second, 0);
    assert_eq!(
        project.call(&["undo", "a", rev], 4)["error"]["code"],
        "stale_undo"
    );
    assert_eq!(project.apply(&undo, 4)["error"]["code"], "stale_undo");
    assert_eq!(project.call(&["show"], 0)["windup"], 3);
    let path = project.0.join("taktvale-windup-01.json");
    fs::write(&path, b"{}").unwrap();
    assert_eq!(
        project.call(&["show"], 2)["error"]["code"],
        "invalid_history"
    );
    fs::remove_file(&path).unwrap();
    assert_eq!(
        project.call(&["show"], 2)["error"]["code"],
        "invalid_history"
    );
    fs::write(path, b"{}").unwrap();
    project.finish(2);
}

#[test]
fn competing_previews_have_exactly_one_winner() {
    let project = Project::new("race");
    let previews = ["2", "3"].map(|ticks| project.call(&["preview", "tester", ticks], 0));
    let mut children = previews.each_ref().map(|p| {
        Command::new(env!("CARGO_BIN_EXE_taktvale"))
            .current_dir(&project.0)
            .args(["windup", "apply", p["id"].as_str().unwrap()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    });
    for (child, p) in children.iter_mut().zip(&previews) {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(p.to_string().as_bytes())
            .unwrap();
    }
    let mut results = children.map(|child| child.wait_with_output().unwrap());
    results.sort_by_key(|r| r.status.code());
    assert_eq!(results[0].status.code(), Some(0));
    assert_eq!(results[1].status.code(), Some(4));
    let winner: Value = serde_json::from_slice(&results[0].stdout).unwrap();
    let loser: Value = serde_json::from_slice(&results[1].stdout).unwrap();
    assert_eq!(loser["error"]["code"], "revision_conflict");
    assert_eq!(project.call(&["show"], 0)["revision"], winner["revision"]);
    project.finish(1);
}

#[test]
fn invalid_edits_and_version_lookups_do_not_touch_storage() {
    let project = Project::new("invalid");
    for ticks in ["0", "1", "9", "x"] {
        assert_eq!(
            project.call(&["preview", "a", ticks], 2)["error"]["code"],
            "invalid_windup"
        );
    }
    assert_eq!(
        project.call(&["preview", "../a", "2"], 2)["error"]["code"],
        "invalid_actor"
    );
    assert_eq!(
        project.call(&["run", "../outside"], 2)["error"]["code"],
        "unknown_version"
    );
    assert_eq!(
        project.call(&["preview", "a", "2", "extra"], 2)["error"]["code"],
        "usage"
    );
    let mut case = sample();
    case["content"] = json!({"version":2,"enemy":[0,1],"windup":2});
    assert_eq!(
        invoke(&["run"], case.to_string().as_bytes(), 2)["error"]["code"],
        "invalid_enemy"
    );
    case["content"]["enemy"] = json!([2, 1]);
    case["content"]["windup"] = json!(9);
    assert_eq!(
        invoke(&["run"], case.to_string().as_bytes(), 2)["error"]["code"],
        "invalid_windup"
    );
    #[cfg(unix)]
    {
        let path = project.0.join("taktvale-windup-01.json");
        std::os::unix::fs::symlink("missing", &path).unwrap();
        assert_eq!(
            project.call(&["show"], 4)["error"]["code"],
            "storage_denied"
        );
        fs::remove_file(path).unwrap();
    }
    project.finish(0);
}
