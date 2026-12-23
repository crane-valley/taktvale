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

#[test]
fn update_a_campaign_without_publishing_a_mismatch_or_clobbering_a_save() {
    let dir = std::env::temp_dir().join(format!("tv-book-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    let source = include_bytes!("../../../viewer/bellback/examples/low-tide/campaign.json");
    fs::write(dir.join("design.json"), source).unwrap();
    let cooked = run(&["book", "cook", "design.json", "first.tvb"], 0);
    assert_eq!(cooked["format"], run(&["schema"], 0)["book"]["format"]);
    let id = cooked["file_blake3_256"].as_str().unwrap();
    assert_eq!(run(&["book", "inspect", "first.tvb", id], 0), cooked);
    let survey = run(&["book", "survey", "first.tvb", id], 0);
    assert_eq!(survey["completed_paths"], 3);
    assert_eq!(survey["title"], "Lanterns at Low Tide");
    assert_eq!(survey["title"], cooked["title"]);
    assert_eq!(cooked["ranges"].as_array().unwrap().len(), 6);
    run(&["book", "export", "first.tvb", id, "edit.json"], 0);
    run(&["book", "check", "edit.json", "first.tvb", id], 0);
    let report = run(
        &[
            "book",
            "check",
            "edit.json",
            "first.tvb",
            id,
            "wharf,cedars",
        ],
        0,
    );
    assert_eq!(report["legs"][1]["chapter"], "cedars");
    assert!(report["legs"][0]["checks"].as_u64().unwrap() > 0);
    assert_eq!(report["outcome"]["ok"], true);
    run(&["book", "run", "first.tvb", id, "wharf", "held.json"], 0);
    run(
        &[
            "book",
            "resume",
            "first.tvb",
            id,
            "held.json",
            "slate,basin,lighthouse",
            "done.json",
        ],
        0,
    );
    run(
        &[
            "book",
            "run",
            "first.tvb",
            id,
            "wharf,slate,basin,lighthouse",
            "direct.json",
        ],
        0,
    );
    assert_eq!(
        fs::read(dir.join("done.json")).unwrap(),
        fs::read(dir.join("direct.json")).unwrap()
    );
    let mut edit: Value =
        serde_json::from_slice(&fs::read(dir.join("edit.json")).unwrap()).unwrap();
    edit["campaign"]["title"] = "A longer way home".into();
    fs::write(dir.join("revised.json"), serde_json::to_vec(&edit).unwrap()).unwrap();
    run(&["book", "check", "revised.json", "first.tvb", id], 3);
    let revised = run(&["book", "cook", "revised.json", "second.tvb"], 0);
    let to = revised["file_blake3_256"].as_str().unwrap();
    let built = run(
        &[
            "book",
            "recook",
            "revised.json",
            "first.tvb",
            id,
            "partial.tvb",
        ],
        0,
    );
    assert_eq!(built["file_blake3_256"], to);
    assert_eq!(built["reused_rows"], serde_json::json!([1, 2, 3, 4, 5]));
    run(
        &[
            "book",
            "resume",
            "second.tvb",
            to,
            "held.json",
            "cedars",
            "lost.json",
        ],
        2,
    );
    assert!(!dir.join("lost.json").exists());
    let diff = run(
        &["book", "diff", "first.tvb", id, "second.tvb", to, "patch"],
        0,
    );
    assert!(diff["bytes"].as_u64().unwrap() < revised["bytes"].as_u64().unwrap());
    let applied = run(
        &["book", "apply", "first.tvb", id, "patch", to, "merged.tvb"],
        0,
    );
    assert_eq!(applied["file_blake3_256"], to);
    assert_eq!(
        fs::read(dir.join("merged.tvb")).unwrap(),
        fs::read(dir.join("second.tvb")).unwrap()
    );
    assert_eq!(
        run(
            &["book", "apply", "first.tvb", id, "patch", to, "merged.tvb"],
            2
        )["error"],
        "output_exists"
    );
    run(
        &["book", "apply", "first.tvb", id, "patch", id, "bad.tvb"],
        2,
    );
    assert!(!dir.join("bad.tvb").exists());
    run(&["book", "inspect", "first.tvb", id, "extra"], 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn offline_outline_rehearses_before_writing_a_portable_project() {
    let dir = std::env::temp_dir().join(format!("tv-outline-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    let guide = run(&["book", "outline", "plan.json"], 0);
    let data = fs::read(dir.join("plan.json")).unwrap();
    let mut plan: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(plan, guide["campaign_outline"]);
    assert_eq!(
        run(&["book", "outline", "plan.json"], 2)["error"],
        "output_exists"
    );
    let report = run(&["book", "compose", "plan.json", "game.json"], 0);
    assert_eq!(report["completed_paths"], 3);
    assert_eq!(report, run(&["book", "compose", "plan.json"], 0));
    assert_eq!(
        run(&["book", "compose", "plan.json", "game.json"], 2)["error"],
        "output_exists"
    );
    let cooked = run(&["book", "cook", "game.json", "game.tvb"], 0);
    assert_eq!(report["campaign"], cooked["campaign"]);
    let play = run(
        &[
            "book",
            "run",
            "game.tvb",
            cooked["file_blake3_256"].as_str().unwrap(),
            "sound,crags,narrows",
        ],
        0,
    );
    assert_eq!(play["complete"], true);
    assert_eq!(play["world_tick"], report["paths"][2]["world_tick"]);
    plan["chapters"][4]["pack"]["timber"] = 0.into();
    let edited = dir.join("draft.json");
    fs::write(&edited, plan.to_string()).unwrap();
    let fail = run(&["book", "compose", "draft.json", "unready.json"], 3);
    assert_eq!(fail["paths"][2]["issue"]["outline_pointer"], "/chapters/4");
    plan["chapters"][4]["health"] = 50.into();
    fs::write(&edited, plan.to_string()).unwrap();
    let limit = run(&["book", "compose", "draft.json", "unready.json"], 2);
    assert_eq!(limit["field"], "/chapters/4/shift/at_hp");
    assert!(!dir.join("unready.json").exists());
    assert_eq!(fs::read(dir.join("plan.json")).unwrap(), data);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn valley_trial_captures_a_lost_crossing_before_the_fixed_project_can_ship() {
    let dir = std::env::temp_dir().join(format!("tv-valley-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    let guide = run(&["book", "valley", "reed.json"], 0);
    let mut draft = guide["valley_outline"].clone();
    assert_eq!(
        draft,
        serde_json::from_slice::<Value>(&fs::read(dir.join("reed.json")).unwrap()).unwrap()
    );
    draft["valleys"][1]["chill_ticks"] = 30.into();
    fs::write(dir.join("cold.json"), draft.to_string()).unwrap();
    run(&["book", "compose", "cold.json", "no.json"], 3);
    assert!(!dir.join("no.json").exists());
    let loss = run(&["book", "trial", "cold.json", "cold.tvb"], 3);
    assert_eq!(loss["ok"], false);
    let old = loss["file_blake3_256"].as_str().unwrap();
    let path = "lanterns,weir";
    let atlas = run(&["book", "atlas", "cold.tvb", old, path, "frozen.html"], 3);
    assert_eq!(atlas["visits"][1]["stage"], "frozen");
    assert_eq!(
        run(&["book", "trial", "reed.json", "cold.tvb"], 2)["error"],
        "output_exists"
    );
    assert_eq!(
        run(
            &["book", "atlas-check", "cold.tvb", old, path, "frozen.html"],
            0
        )["matches"],
        true
    );
    let ok = run(&["book", "trial", "reed.json", "clear.tvb"], 0);
    assert_eq!(ok["completed_paths"], 2);
    run(&["book", "compose", "reed.json", "expanded.json"], 0);
    let cooked = run(&["book", "cook", "expanded.json", "full.tvb"], 0);
    assert_eq!(ok["file_blake3_256"], cooked["file_blake3_256"]);
    assert_eq!(
        fs::read(dir.join("clear.tvb")).unwrap(),
        fs::read(dir.join("full.tvb")).unwrap()
    );
    assert_ne!(old, ok["file_blake3_256"]);
    let delivered = run(
        &[
            "book",
            "atlas",
            "clear.tvb",
            ok["file_blake3_256"].as_str().unwrap(),
            path,
            "won.html",
        ],
        0,
    );
    assert_eq!(delivered["visits"][1]["stage"], "won");
    draft["valleys"][0]["party"][1]["via"][0] = "missing".into();
    fs::write(dir.join("bad.json"), draft.to_string()).unwrap();
    let bad = run(&["book", "trial", "bad.json", "no.tvb"], 2);
    assert_eq!(bad["field"], "/valleys/0/party/1/via/0");
    assert!(!dir.join("no.tvb").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn named_attack_trials_are_labels_on_the_same_cooked_missions() {
    let dir = std::env::temp_dir().join(format!("tv-hunt-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| invoke(&dir, args, code);
    let guide = run(&["book", "hunt", "bell.json"], 0);
    let mut draft = guide["hunt_outline"].clone();
    assert_eq!(
        draft,
        serde_json::from_slice::<Value>(&fs::read(dir.join("bell.json")).unwrap()).unwrap()
    );
    let trial = run(&["book", "trial", "bell.json", "trial.tvb"], 0);
    let summary = run(&["book", "compose", "bell.json", "project.json"], 0);
    assert_eq!(trial["trials"], summary["trials"]);
    let moves = &trial["trials"][1]["attacks"];
    assert_eq!(moves[1]["id"], "long-arc");
    assert_eq!(
        moves[1]["casts_by_phase"],
        serde_json::json!([1, 0, 1, 0, 0])
    );
    assert_eq!(moves[1]["first_cast"], 1343);
    assert_eq!(moves[1]["first_active"], 1415);
    assert_eq!(moves[1]["first_hit"], 1428);
    assert_eq!(moves[2]["id"], "backhand");
    assert_eq!(moves[2]["first_hit"], 1749);
    let cooked = run(&["book", "cook", "project.json", "game.tvb"], 0);
    assert_eq!(trial["file_blake3_256"], cooked["file_blake3_256"]);
    draft["encounters"][0]["phases"]["shifts"][1]["cycle"][0] = "stale".into();
    fs::write(dir.join("bad.json"), draft.to_string()).unwrap();
    let err = run(&["book", "trial", "bad.json", "absent.tvb"], 2);
    assert_eq!(err["field"], "/encounters/0/phases/shifts/1/cycle/0");
    assert!(!dir.join("absent.tvb").exists());
    fs::remove_dir_all(dir).unwrap();
}
