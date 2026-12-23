use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{self, Command},
};
use taktvale_action::frontier::{self, Button, Commands, Journal, Mission, crew::Recording};

fn invoke(dir: &Path, args: &[&str], code: i32) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_taktvale-expedition"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{args:?} {}",
        String::from_utf8_lossy(&result.stdout)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn cook_edit_cut_finish_and_export_from_a_clean_folder() {
    let dir = std::env::temp_dir().join(format!("tv-trip-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    assert_eq!(run(&["schema"], 0)["format"], "TVTRIP01");
    let mut mission = Mission::read(frontier::SAMPLE.as_bytes()).unwrap();
    mission.ticks = 110;
    let source = dir.join("field.json");
    fs::write(&source, serde_json::to_vec(&mission).unwrap()).unwrap();
    let cook = run(&["cook", "mission", "field.json", "field.tvx"], 0);
    let id = cook["file_blake3_256"].as_str().unwrap();
    assert_eq!(
        run(&["check", "mission", "field.json", "field.tvx", id], 0)["matches"],
        true
    );
    assert_eq!(
        run(&["cook", "mission", "field.json", "field.tvx"], 2)["error"],
        "output_exists"
    );
    fs::remove_file(source).unwrap();
    let report = run(&["run", "field.tvx", id], 0);
    assert_eq!(report["tick"], 110);
    assert_eq!(report["finished"], true);
    assert_eq!(
        run(&["inspect", "field.tvx", id], 0)["mission_data"],
        serde_json::json!(mission)
    );
    assert_eq!(
        run(&["cut", "field.tvx", id, "111", "bad.json"], 2)["error"],
        "invalid_boundary"
    );
    assert!(!dir.join("bad.json").exists());
    run(&["export", "field.tvx", id, "original.json"], 0);
    run(&["cut", "field.tvx", id, "57", "cut.json"], 0);
    let product = run(&["cook", "save", "cut.json", "short.tvx"], 0);
    let pid = product["file_blake3_256"].as_str().unwrap();
    assert_eq!(run(&["run", "short.tvx", id], 2)["error"], "product_digest");
    assert_eq!(run(&["run", "short.tvx", pid], 0)["finished"], false);
    let gap = run(&["check", "save", "original.json", "short.tvx", pid], 3);
    assert_eq!(gap["input"], 57);
    assert_eq!(gap["field"], "end");
    let resumed = run(&["finish", "short.tvx", pid, "resumed.json"], 0);
    assert_eq!(resumed["trace"], report["trace"]);
    assert_eq!(
        fs::read(dir.join("original.json")).unwrap(),
        fs::read(dir.join("resumed.json")).unwrap()
    );

    let mut changed = Journal::new(mission).unwrap();
    let mut cmd = Commands::default();
    cmd[0].button = Button::Heavy;
    changed.step(cmd).unwrap();
    let manual = Recording::Local(changed.save());
    fs::write(
        dir.join("manual.json"),
        serde_json::to_vec(&manual).unwrap(),
    )
    .unwrap();
    let edit = run(&["check", "save", "manual.json", "short.tvx", pid], 3);
    assert_eq!(edit["input"], 0);
    assert_eq!(edit["field"], "commands");

    let mut stale = manual.local().clone();
    stale.trace = "0".repeat(64);
    fs::write(dir.join("stale.json"), serde_json::to_vec(&stale).unwrap()).unwrap();
    assert_eq!(
        run(&["cook", "save", "stale.json", "stale.tvx"], 2)["error"],
        "replay_diverged"
    );
    assert!(!dir.join("stale.tvx").exists());
    assert_eq!(
        run(&["check", "save", "stale.json", "short.tvx", pid], 2)["error"],
        "replay_diverged"
    );

    let mut damaged = fs::read(dir.join("short.tvx")).unwrap();
    damaged[15] ^= 4;
    fs::write(dir.join("bad.tvx"), damaged).unwrap();
    assert_eq!(
        run(&["export", "bad.tvx", pid, "bad.json"], 2)["error"],
        "product_digest"
    );
    assert!(!dir.join("bad.json").exists());
    fs::remove_dir_all(dir).unwrap();
}
