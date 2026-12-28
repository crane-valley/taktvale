//! Exercise the shipped command line. Hardware comparisons are opt-in.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[path = "project/world.rs"]
mod world;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("crossing {name} {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn run(&self, args: &[&str], code: i32) -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-crossing"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result.status.code(), Some(code), "{args:?}: {value}");
        if code == 2 {
            assert!(value["error"].is_string());
        }
        value
    }

    fn starter(&self) -> Value {
        self.run(&["init", "Cold night"], 0)
    }
    fn path(&self, file: &str) -> PathBuf {
        self.0.join("Cold night").join(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn startup_cannot_publish_a_take_or_join_a_party() {
    let lab = Scratch::new("invalid startup");
    lab.run(&["startup", "frame", "--save", "take.json"], 2);
    assert!(!lab.0.join("take.json").exists());
    lab.run(&["startup", "present", "join", "37831", "1"], 2);
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "Requires a hardware D3D12 device"]
fn startup_matches_a_single_shot_at_the_selected_boundary() {
    let lab = Scratch::new("startup");
    let shot = lab.run(&["shot", "58", "view.png", "--cedar", "--size", "hd"], 0);
    let early = lab.run(
        &[
            "startup", "frame", "--cedar", "--start", "58", "--size", "hd",
        ],
        0,
    );
    let late = lab.run(
        &[
            "startup",
            "frame",
            "--late-device",
            "--cedar",
            "--start",
            "58",
            "--size",
            "hd",
        ],
        0,
    );
    assert_eq!(early["state"]["session"], shot["session"]);
    assert_eq!(early["state"], late["state"]);
    assert_eq!(
        early["render"]["early_device"],
        taktvale_d3d12::startup_parallelism() >= 2
    );
    assert_eq!(late["render"]["early_device"], false);
    for report in [&early, &late] {
        assert_eq!(report["render"]["rgba_sha256"], shot["rgba_sha256"]);
        assert_eq!(report["render"]["warnings"], 0);
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "Requires a hardware D3D12 device"]
fn captures_reopen_each_guide_and_never_overwrite_a_file() {
    let lab = Scratch::new("captures");
    let cedar = lab.run(&["shot", "58", "a.png", "--cedar", "--size", "hd"], 0);
    let standard = lab.run(&["shot", "32", "b.png", "--size", "hd"], 0);
    let pair = [
        "captures", "shot", "58", "one.png", "--cedar", "--size", "hd", "--next", "shot", "32",
        "two.png", "--size", "hd",
    ];
    let batch = lab.run(&pair, 0);
    for (i, single) in [cedar, standard].into_iter().enumerate() {
        for key in ["session", "rgba_sha256"] {
            assert!(!single[key].is_null());
            assert_eq!(batch["captures"][i]["report"][key], single[key]);
        }
    }
    let saved = fs::read(lab.0.join("two.png")).unwrap();
    let mut failed = pair;
    failed[3] = "three.png";
    let error = lab.run(&failed, 2);
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("Capture 2 failed")
    );
    assert!(lab.0.join("three.png").is_file());
    assert_eq!(fs::read(lab.0.join("two.png")).unwrap(), saved);
}

#[test]
fn create_edit_diagnose_and_replay_a_saved_plan() {
    let lab = Scratch::new("relay");
    let new = lab.starter();
    assert_eq!(new["files"].as_array().unwrap().len(), 4);
    assert!(lab.path("README.md").is_file());
    assert_eq!(read(&lab.path("plan.schema.json")), lab.run(&["schema"], 0));
    let audit = ["audit", "--project", "Cold night"];
    let guide = lab.run(&audit, 0);
    assert_eq!(guide["audit"]["checked"], 186);
    assert_eq!(guide["audit"]["source"], "plan");
    for key in ["plan_sha256", "trace_sha256"] {
        assert!(new[key].is_string());
        assert_eq!(guide[key], new[key]);
    }
    let end = lab.run(
        &[
            "probe",
            "186",
            "--project",
            "Cold night",
            "--save",
            "guide.json",
        ],
        0,
    );
    assert_eq!(end["scene"]["title"], "Frostbank Relay");
    assert_eq!(
        end["session"]["replay"]["trace_sha256"],
        guide["trace_sha256"]
    );
    let early = lab.run(
        &[
            "probe",
            "108",
            "--project",
            "Cold night",
            "--save",
            "partial.json",
        ],
        0,
    );
    let short = lab.run(&["audit", "--take", "partial.json"], 5);
    assert_eq!(short["audit"]["source"], "take");
    assert_eq!(short["complete"], false);
    assert_eq!(short["audit"]["checked"], 108);
    assert_eq!(
        short["trace_sha256"],
        early["session"]["replay"]["trace_sha256"]
    );

    let path = lab.path("plan.json");
    let mut plan = read(&path);
    plan["orders"][7]["tick"] = json!(135);
    fs::write(&path, serde_json::to_vec(&plan).unwrap()).unwrap();
    lab.run(&["init", "Cold night"], 2);
    assert_eq!(read(&path), plan);
    let failed = lab.run(&audit, 5);
    assert_eq!(failed["complete"], true);
    assert_eq!(failed["audit"]["exposures"][0]["tick"], 134);
    assert_eq!(failed["audit"]["unmet"], json!(["warmth"]));
    let saved = lab.run(&["audit", "--take", "guide.json"], 0);
    assert_eq!(guide["trace_sha256"], saved["trace_sha256"]);
    assert_ne!(failed["trace_sha256"], saved["trace_sha256"]);
}

#[test]
fn scene_edits_leave_accepted_inputs_alone_and_sources_are_exclusive() {
    let lab = Scratch::new("scene");
    let new = lab.starter();
    let path = lab.path("scene.json");
    let mut scene = read(&path);
    scene["title"] = json!("West 2-A+B/C.1");
    scene["firebreak"] = json!(0);
    fs::write(&path, serde_json::to_vec(&scene).unwrap()).unwrap();
    let project = ["audit", "--project", "Cold night"];
    assert_eq!(lab.run(&project, 0)["trace_sha256"], new["trace_sha256"]);
    let probe = lab.run(&["probe", "0", "--project", "Cold night"], 0);
    assert_eq!(probe["scene"]["title"], scene["title"]);
    assert_eq!(
        lab.run(&["probe", "0"], 0)["scene"]["title"],
        "Timber Crossing"
    );
    for args in [
        &["audit", "--project", "Cold night", "--hearth"][..],
        &["audit", "--project", "Cold night", "--debug"],
        &["audit", "--project", "Cold night", "--save", "fake.json"],
        &[
            "probe",
            "0",
            "--project",
            "Cold night",
            "--scene",
            "Cold night/scene.json",
        ],
        &[
            "probe",
            "0",
            "--scene",
            "Cold night/scene.json",
            "--project",
            "Cold night",
        ],
        &[
            "probe",
            "0",
            "--plan",
            "Cold night/plan.json",
            "--project",
            "Cold night",
        ],
        &[
            "probe",
            "0",
            "--project",
            "Cold night",
            "--plan",
            "Cold night/plan.json",
        ],
    ] {
        lab.run(args, 2);
    }
    assert!(!lab.0.join("fake.json").exists());
    for (field, value) in [
        ("title", json!("")),
        ("title", json!(" Left")),
        ("title", json!("New\nline")),
        ("title", json!("12345678901234567")),
        ("title", json!("☃")),
        ("firebreak", json!(-0.1)),
        ("firebreak", json!(3.1)),
    ] {
        let mut bad = scene.clone();
        bad[field] = value;
        fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        lab.run(&project, 2);
    }
    lab.run(&["audit", "--plan", "Cold night/plan.json"], 0);
}

#[test]
fn survey_draws_only_the_accepted_prefix_and_binds_the_svg_to_its_report() {
    use sha2::{Digest, Sha256};
    let lab = Scratch::new("survey");
    lab.starter();
    let probe = lab.run(
        &[
            "probe",
            "107",
            "--project",
            "Cold night",
            "--save",
            "prefix.json",
        ],
        0,
    );
    let report = lab.run(
        &[
            "survey",
            "107",
            "--take",
            "prefix.json",
            "--scene",
            "Cold night/scene.json",
            "--svg",
            "map one.svg",
        ],
        0,
    );
    assert_eq!(report["survey"]["available"], 107);
    assert_eq!(report["survey"]["turns_left"], 79);
    assert_eq!(report["survey"]["source"], "take");
    assert_eq!(report["survey"]["title"], "Frostbank Relay");
    assert_eq!(
        report["trace_sha256"],
        probe["session"]["replay"]["trace_sha256"]
    );
    assert_eq!(report["survey"]["first_arrival_boundary"], Value::Null);
    assert_eq!(report["complete"], false);
    let map = lab.0.join("map one.svg");
    let svg = fs::read_to_string(&map).unwrap();
    assert!(svg.starts_with("<svg ") && svg.ends_with("</svg>\n"));
    assert!(svg.contains("Frostbank Relay at boundary 107 of 186"));
    assert!(svg.contains(&report["trace_sha256"].as_str().unwrap()[..16]));
    for marker in [
        "fox", "seat-1", "seat-2", "seat-3", "seat-4", "goal", "heat", "tend",
    ] {
        assert!(svg.contains(&format!("id=\"{marker}\"")));
    }
    assert!(!svg.contains("<script") && !svg.contains("href="));
    assert_eq!(
        report["svg"]["sha256"],
        format!("{:x}", Sha256::digest(svg.as_bytes()))
    );
    assert_eq!(report["svg"]["bytes"], svg.len());
    let again = lab.run(
        &[
            "survey",
            "107",
            "--take",
            "prefix.json",
            "--scene",
            "Cold night/scene.json",
            "--svg",
            "next.svg",
        ],
        0,
    );
    assert_eq!(again["svg"]["sha256"], report["svg"]["sha256"]);
    let guide = lab.run(&["survey", "107", "--project", "Cold night"], 0);
    assert_eq!(guide["trace_sha256"], report["trace_sha256"]);
    assert_eq!(guide["survey"]["fox"], report["survey"]["fox"]);
    assert!(guide.get("svg").is_none());
    for args in [
        &[
            "survey",
            "108",
            "--take",
            "prefix.json",
            "--svg",
            "never.svg",
        ][..],
        &["survey", "1", "--svg", "map one.svg"],
        &["survey", "2", "--svg", "never.svg", "--svg", "foo.svg"],
        &["survey", "2", "--svg", "never.png"],
        &["survey", "2", "--svg", "missing/never.svg"],
        &["survey", "2", "--svg", "never.svg", "--save", "never.json"],
        &["survey", "2", "--svg", "never.svg", "--focus", "fox"],
        &["survey", "2", "--svg", "never.svg", "--host", "offline"],
        &["survey", "2", "--svg", "never.svg", "--debug"],
        &["probe", "2", "--svg", "never.svg"],
    ] {
        lab.run(args, 2);
    }
    let mut scene = read(&lab.path("scene.json"));
    scene["title"] = json!("<script/>");
    fs::write(lab.path("scene.json"), serde_json::to_vec(&scene).unwrap()).unwrap();
    lab.run(
        &[
            "survey",
            "2",
            "--project",
            "Cold night",
            "--svg",
            "never.svg",
        ],
        2,
    );
    for name in ["never.svg", "never.png", "never.json", "foo.svg"] {
        assert!(!lab.0.join(name).exists());
    }
    assert_eq!(fs::read_to_string(&map).unwrap(), svg);
}

#[test]
fn survey_is_diagnostic_even_after_a_lost_goal() {
    let lab = Scratch::new("loss");
    lab.starter();
    let path = lab.path("plan.json");
    let mut plan = read(&path);
    plan["orders"][7]["tick"] = json!(135);
    fs::write(path, serde_json::to_vec(&plan).unwrap()).unwrap();
    let late = lab.run(&["audit", "--project", "Cold night"], 5);
    let report = lab.run(
        &[
            "survey",
            "186",
            "--project",
            "Cold night",
            "--svg",
            "lost.svg",
        ],
        0,
    );
    assert_eq!(report["complete"], true);
    assert_eq!(report["success"], false);
    assert_eq!(report["trace_sha256"], late["trace_sha256"]);
    assert_eq!(
        report["survey"]["seats"][1]["first_exposure"]["boundary"],
        135
    );
    let svg = fs::read_to_string(lab.0.join("lost.svg")).unwrap();
    assert!(svg.contains("UNMET GOALS") && svg.contains("B135"));
    let original = lab.run(&["survey", "0"], 0);
    assert_eq!(original["survey"]["survival"], Value::Null);
    let hearth = lab.run(&["survey", "0", "--hearth"], 0);
    assert!(hearth["survey"]["survival"].is_object());
}

#[test]
fn trace_carriers_across_cells_without_changing_their_route() {
    use sha2::{Digest, Sha256};
    let lab = Scratch::new("handoff");
    let args = ["handoff", "57", "--svg", "cell map.svg"];
    let mut receipt = lab.run(&args, 0);
    let map = lab.0.join("cell map.svg");
    let svg = fs::read_to_string(&map).unwrap();
    assert!(svg.contains("Cedar Run / Input 57 / Boundary 58"));
    assert!(svg.contains("id=\"owner-grid\"") && svg.contains("9007199254741048"));
    assert!(svg.contains("0 to 3") && svg.contains("4 to 7"));
    assert!(!svg.contains("<script") && !svg.contains("href="));
    assert_eq!(
        receipt["svg"]["sha256"],
        format!("{:x}", Sha256::digest(svg.as_bytes()))
    );
    receipt.as_object_mut().unwrap().remove("svg");
    assert_eq!(lab.run(&["handoff", "57", "--cedar"], 0), receipt);
    assert_eq!(receipt["moved"], json!([1, 3]));
    assert_eq!(receipt["index"]["first_loaded"], 57);
    assert_eq!(receipt["after"]["carried"], 8);
    assert_eq!(receipt["after"]["world_tick"], "9007199254741048");
    lab.run(&args, 2);
    assert_eq!(fs::read_to_string(&map).unwrap(), svg);

    lab.run(&["init", "Cedar", "--cedar"], 0);
    let mut config = lab.run(&["placement"], 0);
    let path = lab.0.join("zones.json");
    let placed = [
        "handoff",
        "57",
        "--project",
        "Cedar",
        "--placement",
        "zones.json",
    ];
    fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    assert_eq!(lab.run(&placed, 0), receipt);
    config["anchor"]["region"] = json!([i32::MIN + 2, 0, i32::MAX - 2]);
    config["cell_metres"] = json!(1);
    fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    let edge = lab.run(&[&placed[..], &["--svg", "distant.svg"]].concat(), 0);
    assert_ne!(edge["after"]["tip"], receipt["after"]["tip"]);
    assert_ne!(
        edge["after"]["residents"][0]["cell"],
        receipt["after"]["residents"][0]["cell"]
    );
    assert_eq!(edge["crossing_trace"], receipt["crossing_trace"]);
    assert!(
        fs::read_to_string(lab.0.join("distant.svg"))
            .unwrap()
            .contains("1 m CELLS")
    );
    config["cell_metres"] = json!(3);
    fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();
    lab.run(&[&placed[..], &["--svg", "bad.svg"]].concat(), 2);
    assert!(!lab.0.join("bad.svg").exists());
    lab.run(&["survey", "58", "--placement", "zones.json"], 2);
    lab.run(&["handoff", "248"], 2);
    lab.run(&["handoff", "57", "--save", "unwanted.json"], 2);
    lab.run(&["handoff", "57", "--svg", "unwanted.json"], 2);
    assert!(!lab.0.join("unwanted.json").exists());
}

#[test]
fn create_a_hauling_project_and_locate_a_missed_delivery() {
    let lab = Scratch::new("cedar");
    let built = lab.run(&["init", "Cedar Run", "--cedar"], 0);
    assert_eq!(built["ticks"], 248);
    let root = lab.0.join("Cedar Run");
    let path = root.join("plan.json");
    let mut plan = read(&path);
    assert_eq!(plan, lab.run(&["cedar"], 0));
    let audit = ["audit", "--project", "Cedar Run"];
    let guide = lab.run(&audit, 0);
    assert_eq!(guide, lab.run(&["audit", "--cedar"], 0));
    assert_eq!(guide["trace_sha256"], built["trace_sha256"]);
    assert_eq!(guide["audit"]["first_arrival_boundary"], 240);
    let shot = lab.run(
        &[
            "probe",
            "58",
            "--project",
            "Cedar Run",
            "--save",
            "loaded.json",
        ],
        0,
    );
    assert_eq!(shot["scene"]["title"], "Cedar Run");
    assert!(shot["depot_px"].is_array());
    let report = lab.run(
        &[
            "survey",
            "58",
            "--take",
            "loaded.json",
            "--svg",
            "loaded.svg",
        ],
        0,
    );
    assert_eq!(report["state"]["hauling"]["carried"], json!([4, 0, 4, 0]));
    assert_eq!(report["survey"]["hauling"], plan["hauling"]);
    let partial = lab.run(
        &[
            "handoff",
            "57",
            "--take",
            "loaded.json",
            "--scene",
            "Cedar Run/scene.json",
            "--svg",
            "take.svg",
        ],
        0,
    );
    assert_eq!(partial["end"], 58);
    assert_eq!(partial["index"]["next"], Value::Null);
    assert_eq!(partial["crossing_trace"], report["trace_sha256"]);
    assert_eq!(
        partial["after"]["residents"],
        lab.run(&["handoff", "57"], 0)["after"]["residents"]
    );
    lab.run(
        &[
            "handoff",
            "58",
            "--take",
            "loaded.json",
            "--svg",
            "future.svg",
        ],
        2,
    );
    assert!(!lab.0.join("future.svg").exists());
    assert_eq!(report["state"]["supplies"]["timber"], 0);
    let svg = fs::read_to_string(lab.0.join("loaded.svg")).unwrap();
    for word in [
        "id=\"depot\"",
        "id=\"drop-range\"",
        "Log 0 / Depot 0",
        ">Load<",
    ] {
        assert!(svg.contains(word));
    }
    for order in plan["orders"].as_array_mut().unwrap() {
        if order["action"] == "build" {
            order["tick"] = json!(85);
        }
    }
    fs::write(&path, serde_json::to_vec(&plan).unwrap()).unwrap();
    let failed = lab.run(&audit, 5);
    assert_eq!(failed["success"], false);
    assert_eq!(failed["state"]["supplies"]["timber"], 8);
    assert!(
        failed["audit"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["seat"] == 2 && r["result"] == "missing_timber")
    );
    lab.run(&["init", "Cedar Run", "--cedar"], 2);
    assert_eq!(read(&path), plan);
}

#[test]
fn compose_a_brief_review_an_interaction_and_preserve_previous_work() {
    let lab = Scratch::new("dispatch");
    let instructions = lab.0.join("team brief.json");
    let out = lab.0.join("team plan.json");
    lab.run(&["brief", "team brief.json"], 0);
    let mut brief = read(&instructions);
    assert_eq!(brief, lab.run(&["brief"], 0));
    let schema = lab.run(&["brief-schema"], 0);
    assert_eq!(schema["properties"]["stages"]["maxItems"], 64);
    let cmd = ["compose", "team brief.json", "--out", "team plan.json"];
    let result = lab.run(&cmd, 0);
    let plan = read(&out);
    assert_eq!(plan, result["crossing"]);
    let audit = lab.run(&["audit", "--plan", "team plan.json"], 0);
    assert_eq!(audit["trace_sha256"], result["trace_sha256"]);
    let mark = &result["composition"]["stages"][1]["tasks"][0];
    let tick = mark["boundary"].to_string();
    let shot = lab.run(
        &[
            "probe",
            &tick,
            "--plan",
            "team plan.json",
            "--focus",
            mark["focus"].as_str().unwrap(),
        ],
        0,
    );
    assert_eq!(
        shot["session"]["replay"]["state"]["hauling"]["carried"][0],
        4
    );
    assert!(shot["players_px"][0].is_array());
    brief["stages"][1]["tasks"][0]["job"] = json!("deposit");
    fs::write(&instructions, serde_json::to_vec(&brief).unwrap()).unwrap();
    lab.run(&cmd, 2);
    lab.run(&["brief", "team brief.json"], 2);
    assert_eq!(read(&instructions), brief);
    assert_eq!(read(&out), plan);
    let failed = lab.run(&["compose", "team brief.json", "--out", "try.json"], 5);
    assert_eq!(failed["composition"]["problem"]["code"], "empty_hands");
    let saved = lab.run(&["audit", "--plan", "try.json"], 5);
    assert_eq!(failed["trace_sha256"], saved["trace_sha256"]);
    lab.run(&["compose", "team brief.json", "--out", "try.png"], 2);
    lab.run(&["compose", "team plan.json", "--out", "invalid.json"], 2);
    assert!(!lab.0.join("invalid.json").exists());
}

#[test]
fn retake_the_same_turns_with_a_different_performance() {
    let lab = Scratch::new("acting");
    let start = ["init", "Watch", "--watch"];
    let created = lab.run(&start, 0);
    lab.run(&start, 2);
    lab.run(&["init", "Other", "--cedar", "--watch"], 2);
    assert!(!lab.0.join("Other").exists());
    assert_eq!(
        created["trace_sha256"],
        "fe3443cd20c10ec6886b8edb6996182365d9adf67afbf720b65a11f2ab7ad087"
    );
    assert_eq!(
        read(&lab.0.join("Watch/acting.schema.json")),
        lab.run(&["acting-schema"], 0)
    );
    assert_eq!(
        read(&lab.0.join("Watch/tasks.schema.json")),
        lab.run(&["brief-schema"], 0)
    );
    let rebuilt = lab.run(&["compose", "Watch/tasks.json", "--out", "Second.json"], 0);
    assert_eq!(created["plan_sha256"], rebuilt["plan_sha256"]);
    assert_eq!(
        read(&lab.0.join("Second.json")),
        read(&lab.0.join("Watch/plan.json"))
    );
    let a = ["--acting", "Watch/acting.json"];
    let args = ["probe", "172", "--project", "Watch"];
    let plain = lab.run(&[&args[..], &["--save", "Plain.json"]].concat(), 0);
    let acted = lab.run(&[&args[..], &a, &["--save", "Waved.json"]].concat(), 0);
    assert!(plain.get("poses").is_none());
    assert_eq!(acted["session"], plain["session"]);
    assert_eq!(acted["poses"][0]["gesture"], "wave");
    assert_eq!(acted["poses"][1]["face"], "joy");
    assert_eq!(acted["poses"][2]["face"], "worry");
    assert_eq!(acted["poses"][3]["gesture"], "warm");
    assert_ne!(acted["actor_triangles"], plain["actor_triangles"]);
    assert_eq!(
        fs::read(lab.0.join("Plain.json")).unwrap(),
        fs::read(lab.0.join("Waved.json")).unwrap()
    );
    let replay = [
        "probe",
        "172",
        "--take",
        "Plain.json",
        "--scene",
        "Watch/scene.json",
    ];
    let again = lab.run(&[&replay[..], &a].concat(), 0);
    assert_eq!(acted["session"]["replay"], again["session"]["replay"]);
    assert_eq!(acted["poses"], again["poses"]);
    let close = lab.run(
        &[
            "probe",
            "172",
            "--plan",
            "Watch/plan.json",
            "--scene",
            "Watch/portrait.json",
            "--acting",
            "Watch/acting.json",
        ],
        0,
    );
    assert_eq!(close["session"], acted["session"]);
    assert_ne!(close["poses"][0]["yaw"], acted["poses"][0]["yaw"]);
    assert_eq!(close["poses"][2], acted["poses"][2]);
    let mut sheet = read(&lab.0.join("Watch/acting.json"));
    sheet["cues"][4]["gesture"] = json!("cheer");
    fs::write(lab.0.join("new.json"), serde_json::to_vec(&sheet).unwrap()).unwrap();
    let changed = lab.run(&[&replay[..], &["--acting", "new.json"]].concat(), 0);
    assert_eq!(changed["session"]["replay"], acted["session"]["replay"]);
    assert_eq!(changed["poses"][0]["gesture"], "cheer");
    lab.run(&[&args[..], &a, &a].concat(), 2);
    lab.run(
        &[
            "audit",
            "--project",
            "Watch",
            "--acting",
            "Watch/acting.json",
        ],
        2,
    );
    lab.run(
        &[
            "survey",
            "172",
            "--project",
            "Watch",
            "--acting",
            "Watch/acting.json",
        ],
        2,
    );
    lab.run(
        &[
            "probe",
            "1",
            "--acting",
            "Watch/acting.json",
            "--save",
            "bad.json",
        ],
        2,
    );
    assert!(!lab.0.join("bad.json").exists());
}

#[test]
fn storyboard_tracks_accepted_events_and_stops_at_the_end_of_a_take() {
    let lab = Scratch::new("storyboard");
    let plan = lab.run(&["init", "Camp", "--watch"], 0);
    let composed = lab.run(
        &[
            "storyboard",
            "--tasks",
            "Camp/tasks.json",
            "--scene",
            "Camp/scene.json",
        ],
        0,
    );
    let general = lab.run(&["storyboard", "--project", "Camp"], 0);
    assert_eq!(composed["source"], "tasks");
    assert_eq!(composed["outcome"], "complete");
    assert_eq!(composed["rendered"], false);
    assert_eq!(composed["plan_sha256"], plan["plan_sha256"]);
    assert_eq!(composed["trace_sha256"], plan["trace_sha256"]);
    assert_eq!(composed["shots"], general["shots"]);
    assert_eq!(composed["events"]["pickup"]["boundary"], 9);
    assert_eq!(composed["events"]["light"]["boundary"], 100);
    assert_eq!(composed["events"]["arrival"]["boundary"], 208);
    let directed = lab.run(
        &[
            "storyboard",
            "--project",
            "Camp",
            "--shots",
            "Camp/shots.json",
            "--acting",
            "Camp/acting.json",
        ],
        0,
    );
    let frames = directed["shots"].as_array().unwrap();
    assert_eq!(
        frames
            .iter()
            .map(|s| s["tick"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [5, 44, 68, 110, 172, 208]
    );
    assert_eq!(frames[3]["camera"], directed["scene"]["camera"]);
    assert_eq!(frames[4]["poses"][0]["gesture"], "wave");
    let same = lab.run(
        &[
            "probe",
            "172",
            "--plan",
            "Camp/plan.json",
            "--scene",
            "Camp/portrait.json",
            "--acting",
            "Camp/acting.json",
        ],
        0,
    );
    assert_eq!(frames[4]["camera"], same["scene"]["camera"]);
    assert_eq!(frames[4]["poses"], same["poses"]);
    assert_eq!(
        frames[4]["trace_sha256"],
        same["session"]["replay"]["trace_sha256"]
    );
    let probe = lab.run(
        &["probe", "110", "--project", "Camp", "--save", "Half.json"],
        0,
    );
    let early = lab.run(
        &[
            "storyboard",
            "--take",
            "Half.json",
            "--scene",
            "Camp/scene.json",
            "--acting",
            "Camp/acting.json",
        ],
        0,
    );
    assert_eq!(early["outcome"], "partial");
    assert_eq!(early["through"], 110);
    assert!(early["events"].get("arrival").is_none());
    let last = early["shots"].as_array().unwrap().last().unwrap();
    assert_eq!(last["tick"], 110);
    assert_eq!(last["poses"][0]["gesture"], "warm");
    assert_eq!(
        last["trace_sha256"],
        probe["session"]["replay"]["trace_sha256"]
    );
    assert_eq!(last["state"], probe["session"]["replay"]["state"]);
    let list = lab.0.join("cuts.json");
    let cuts = json!({"version":1,"shots":[
        {"title":"Fire","on":"light","offset":10},
        {"title":"Carry","on":"pickup","offset":6},
        {"title":"Wide","tick":110},
        {"title":"First spark","on":"light","offset":-1}
    ]});
    fs::write(list, serde_json::to_vec(&cuts).unwrap()).unwrap();
    let requested = lab.run(
        &["storyboard", "--take", "Half.json", "--shots", "cuts.json"],
        0,
    );
    assert_eq!(requested["shots"][0]["tick"], 15);
    assert_eq!(
        requested["shots"][0]["state"]["hauling"]["carried"],
        json!([4, 0, 4, 0])
    );
    assert_eq!(requested["shots"][1]["tick"], 99);
    assert_eq!(requested["shots"][2]["title"], "Fire");
    assert_eq!(requested["shots"][3]["title"], "Wide");
    lab.run(
        &["probe", "0", "--project", "Camp", "--save", "Opening.json"],
        0,
    );
    let empty = lab.run(&["storyboard", "--take", "Opening.json"], 0);
    assert_eq!(empty["shots"].as_array().unwrap().len(), 1);
    assert_eq!(empty["shots"][0]["tick"], 0);
}

#[test]
fn storyboard_locates_a_stopped_job_and_a_recovered_error() {
    let lab = Scratch::new("stopped");
    let known = lab.run(&["storyboard"], 0);
    assert_eq!(known["events"]["rejected"]["boundary"], 2);
    assert_eq!(known["events"]["rejected"]["reason"], "missing_timber");
    assert_eq!(known["outcome"], "complete");
    let mut brief = lab.run(&["brief"], 0);
    brief["stages"][1]["tasks"][0]["job"] = json!("deposit");
    fs::write(
        lab.0.join("wrong.json"),
        serde_json::to_vec(&brief).unwrap(),
    )
    .unwrap();
    let failed = lab.run(&["compose", "wrong.json"], 5);
    let board = lab.run(&["storyboard", "--tasks", "wrong.json"], 0);
    assert_eq!(board["outcome"], "assignment_failed");
    assert_eq!(board["problem"], failed["composition"]["problem"]);
    assert_eq!(board["events"]["problem"]["reason"], "empty_hands");
    assert_eq!(
        board["events"]["problem"]["boundary"],
        board["problem"]["boundary"]
    );
    assert_eq!(board["trace_sha256"], failed["trace_sha256"]);
    let shot = board["shots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["on"] == "problem")
        .unwrap();
    assert_eq!(shot["state"]["players"][0], board["problem"]["feet"]);
    assert!(board["events"]["exposure"].is_object());
    assert!(board["shots"].as_array().unwrap().len() <= 12);
}

#[test]
fn bad_storyboards_fail_before_publication() {
    let lab = Scratch::new("invalid cuts");
    let shot = json!({"title":"One","tick":0});
    let cuts = lab.0.join("sheet.json");
    for entry in [
        json!({"title":"Both","tick":0,"on":"opening"}),
        json!({"title":"Missing","on":"exposure"}),
        json!({"title":"Early","on":"opening","offset":-1}),
        json!({"title":"Late","on":"closing","offset":1}),
        json!({"title":"Out","tick":181}),
        json!({"title":"Ambiguous","tick":0,"offset":0}),
        json!({"title":"Blank","tick":0,"camera":null}),
        json!({"title":"Wrong target","tick":1,"camera":{"focus":"hearth","distance":5,"azimuth":30,"elevation":28,"vertical_fov":33,"target_offset":[0,0,0]}}),
        json!({"title":"Wrong lens","tick":1,"camera":{"focus":"fox","distance":0,"azimuth":30,"elevation":28,"vertical_fov":33,"target_offset":[0,0,0]}}),
        json!({"title":" ","tick":1}),
        json!({"title":"Test","tick":1,"image":"borrowed.png"}),
        json!(["A", "opening", null, 0, null]),
    ] {
        fs::write(
            &cuts,
            serde_json::to_vec(&json!({"version":1,"shots":[entry]})).unwrap(),
        )
        .unwrap();
        lab.run(&["storyboard", "--shots", "sheet.json"], 2);
    }
    for items in [vec![], vec![shot; 13]] {
        fs::write(
            &cuts,
            serde_json::to_vec(&json!({"version":1,"shots":items})).unwrap(),
        )
        .unwrap();
        lab.run(&["storyboard", "--shots", "sheet.json"], 2);
    }
    lab.run(
        &["storyboard", "--shots", "sheet.json", "--out", "rejected"],
        2,
    );
    for bad in [
        "storyboard --debug",
        "storyboard --warp",
        "storyboard --seat 1",
        "storyboard --size 4k",
        "storyboard --focus fox",
        "storyboard --distance 7",
        "storyboard --start 14",
        "storyboard --save take.json",
        "storyboard --shots sheet.json --shots sheet.json",
        "probe 3 --shots sheet.json",
        "play --out rejected",
    ] {
        lab.run(&bad.split_whitespace().collect::<Vec<_>>(), 2);
    }
    assert!(!lab.0.join("rejected").exists());
}
