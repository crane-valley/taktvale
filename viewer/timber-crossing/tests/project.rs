//! Exercise the shipped command line without creating a window or a GPU.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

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
