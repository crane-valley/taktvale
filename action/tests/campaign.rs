//! Exercise the files a player host, a dedicated server and a campaign share.
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf, process::Command};

struct Run(PathBuf);
impl Run {
    fn new(name: &str) -> Self {
        let root = env::temp_dir().join(format!("beacon road {name} {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let trip = Self(root);
        let output = trip.call(&["new", "Book"], 0);
        assert_eq!(output["missions"].as_array().unwrap().len(), 4);
        trip
    }
    fn call(&self, args: &[&str], code: i32) -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .current_dir(&self.0)
            .arg("campaign")
            .args(args)
            .output()
            .unwrap();
        let doc: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result.status.code(), Some(code), "{args:?} {doc}");
        assert_eq!(doc["ok"], code == 0);
        doc
    }
    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.join(file)).unwrap()
    }
    fn edit(&self, file: &str, pointer: &str, new: Value) {
        let mut doc: Value = serde_json::from_slice(&self.read(file)).unwrap();
        *doc.pointer_mut(pointer).unwrap() = new;
        fs::write(self.0.join(file), serde_json::to_vec(&doc).unwrap()).unwrap();
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn host_delivery_advances_once_and_can_be_taken_to_another_folder() {
    let r = Run::new("claim");
    let report = r.call(&["run", "Book", "spark", "Rehearsal"], 0);
    assert_eq!(report["complete"], false);
    assert_eq!(report["next"][0]["id"], "ford");
    let launch = r.call(&["start", "Book", "spark", "Launch"], 0);
    assert_eq!(launch["departure"]["chapter"], "spark");
    assert_eq!(
        r.read("Launch/start.json"),
        r.read("Rehearsal/leg-spark/start.json")
    );
    for path in ["Launch/start.json", "Book/mission-spark.json"] {
        r.call(&["claim", "Book", "spark", path, "After"], 1);
        assert!(!r.0.join("After").exists());
    }
    let after = r.call(
        &[
            "claim",
            "Book",
            "spark",
            "Rehearsal/leg-spark/save.json",
            "After",
        ],
        0,
    );
    assert_eq!(after, report);
    let saved = r.read("After/progress.json");
    assert_eq!(saved, r.read("Rehearsal/progress.json"));
    r.call(&["run", "Book", "spark", "After"], 1);
    assert_eq!(r.read("After/progress.json"), saved);
    fs::rename(r.0.join("Book"), r.0.join("Other place")).unwrap();
    assert_eq!(
        r.call(
            &["status", "Other place", "--from", "After/progress.json"],
            0
        ),
        report
    );
    r.call(
        &[
            "claim",
            "Other place",
            "spark",
            "Rehearsal/leg-spark/save.json",
            "Again",
            "--from",
            "After/progress.json",
        ],
        1,
    );
    assert!(!r.0.join("Again").exists());
    let next = r.call(
        &[
            "start",
            "Other place",
            "ford",
            "Across",
            "--from",
            "After/progress.json",
        ],
        0,
    );
    assert_eq!(next["departure"]["deployment"]["supplies"]["timber"], 2);
    r.edit("Other place/mission-ford.json", "/boss/health", json!(825));
    r.call(
        &["status", "Other place", "--from", "After/progress.json"],
        1,
    );
}

#[test]
fn a_failed_rehearsal_retains_playable_evidence_but_no_rewards() {
    let r = Run::new("late");
    r.edit("Book/mission-spark.json", "/ticks", json!(24));
    let entry = r.call(&["status", "Book"], 0);
    let check = r.call(&["check", "Book"], 3);
    assert_eq!(check["paths"][0]["issue"]["code"], "delivery_required");
    assert_eq!(check["trials"][0]["remaining"]["next"], "forge_gear");
    let late = r.call(&["run", "Book", "spark,ford", "Late"], 3);
    assert_eq!(late["head"], entry["head"]);
    assert_eq!(late["depot"], entry["depot"]);
    assert_eq!(late["failed"]["chapter"], "spark");
    assert_eq!(late["failed"]["outcome"]["tick"], 24);
    assert!(!r.0.join("Late/leg-ford").exists());
    assert_eq!(
        r.call(&["status", "Book", "--from", "Late/progress.json"], 0),
        entry
    );
    r.call(
        &[
            "claim",
            "Book",
            "spark",
            "Late/leg-spark/save.json",
            "Reward",
        ],
        1,
    );
    assert!(!r.0.join("Reward").exists());
}

#[test]
fn reject_reserved_paths_oversize_and_locked_routes_before_publishing() {
    let r = Run::new("files");
    r.call(&["new", "Book"], 1);
    r.call(&["run", "Book", "quarry,crown", "Out"], 1);
    r.call(&["start", "Book", "not-a-chapter", "Out"], 1);
    r.edit(
        "Book/campaign.json",
        "/chapters/0/id",
        json!("../unrelated"),
    );
    let rejected = r.call(&["start", "Book", "spark", "Out"], 1);
    assert_eq!(rejected["message"], "chapter_id");
    fs::write(r.0.join("Book/campaign.json"), vec![b' '; 16_385]).unwrap();
    assert_eq!(r.call(&["status", "Book"], 1)["message"], "input_limit");
    assert!(!r.0.join("Out").exists());
}

#[test]
fn find_an_unaffordable_branch_before_writing_a_save() {
    let r = Run::new("cost");
    r.edit("Book/campaign.json", "/chapters/2/pack/stone", json!(3));
    let report = r.call(&["check", "Book"], 3);
    assert_eq!(report["completed_paths"], 1);
    assert_eq!(report["trials"].as_array().unwrap().len(), 3);
    assert_eq!(
        report["paths"][0]["path"],
        json!(["spark", "ford", "crown"])
    );
    assert_eq!(report["paths"][1]["issue"]["code"], "depot_shortage");
    assert_eq!(report["paths"][1]["issue"]["pointer"], "/chapters/2");
    assert_eq!(report["paths"][1]["issue"]["missing"]["stone"], 1);
    r.call(&["run", "Book", "spark,quarry", "No run"], 1);
    assert!(!r.0.join("No run").exists());
    assert_eq!(fs::read_dir(&r.0).unwrap().count(), 1);
}
