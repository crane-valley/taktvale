//! A journal can travel without the installation or the original route.
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

struct Demo(PathBuf);
impl Drop for Demo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Demo {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("Ridgewater finder {name} {}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let trip = Self(folder);
        fs::write(trip.0.join("source.json"), taktvale_observer::wilds::SAMPLE).unwrap();
        trip.run(
            &["reference", "source.json", "0", "0", "205", "dusk.rwv"],
            0,
        );
        fs::write(
            trip.0.join("brief.json"),
            include_bytes!("../examples/three-moments.json"),
        )
        .unwrap();
        fs::write(
            trip.0.join("demo.json"),
            include_bytes!("../examples/field-trip.json"),
        )
        .unwrap();
        trip
    }
    fn write(&self, name: &str, what: &Value) {
        fs::write(self.0.join(name), serde_json::to_vec(what).unwrap()).unwrap()
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
    fn run(&self, args: &[&str], exit: i32) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-ridgewater"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(exit), "{args:?} {v}");
        assert_eq!(v["ok"], exit == 0);
        v
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn startup_rejects_a_bad_journal_before_opening_the_finder() {
    let trip = Demo::new("invalid startup");
    trip.run(
        &[
            "startup",
            "frame",
            "dusk.rwv",
            "brief.json",
            "--resume",
            "missing.json",
        ],
        2,
    );
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "Requires a hardware D3D12 device"]
fn startup_matches_the_resumed_viewfinder() {
    let trip = Demo::new("startup");
    let preview = trip.run(
        &["preview", "dusk.rwv", "brief.json", "demo.json", "view.png"],
        0,
    );
    for late in [false, true] {
        let mut args = vec!["startup", "frame"];
        if late {
            args.push("--late-device");
        }
        args.extend(["dusk.rwv", "brief.json", "--resume", "demo.json"]);
        let v = trip.run(&args, 0);
        assert_eq!(v["state"], preview["session"]);
        assert_eq!(v["render"]["rgba_sha256"], preview["rgba_sha256"]);
        assert_eq!(v["render"]["warnings"], 0);
        assert_eq!(
            v["render"]["early_device"],
            !late && taktvale_d3d12::startup_parallelism() >= 2
        );
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "Requires a hardware D3D12 device"]
fn captures_match_fresh_previews_across_a_camera_change() {
    let trip = Demo::new("captures");
    trip.write(
        "wide.json",
        &serde_json::json!({"version":1, "steps":["wider"]}),
    );
    let preview = |steps, png| ["preview", "dusk.rwv", "brief.json", steps, png];
    let mut jobs = vec!["captures"];
    let mut expected = Vec::new();
    for (step, original, grouped) in [
        ("demo.json", "a.png", "first.png"),
        ("wide.json", "b.png", "second.png"),
    ] {
        expected.push(trip.run(&preview(step, original), 0));
        if expected.len() > 1 {
            jobs.push("--next");
        }
        jobs.extend(preview(step, grouped));
    }
    let result = trip.run(&jobs, 0);
    let captures = result["captures"].as_array().unwrap();
    assert_eq!(captures.len(), 2);
    for (row, mut single) in captures.iter().zip(expected) {
        let mut report = row["report"].clone();
        assert_eq!(report["stage"]["warnings"], 0);
        for v in [&mut single, &mut report] {
            for node in v["stage"]["device"]["capabilities"]["nodes"]
                .as_array_mut()
                .unwrap()
            {
                node["video_memory"] = Value::Null;
            }
        }
        assert_eq!(report, single);
    }
    assert_eq!(trip.read("first.png"), trip.read("a.png"));
    assert_eq!(trip.read("second.png"), trip.read("b.png"));
}

#[test]
fn complete_and_replay_the_journal_then_pin_each_input() {
    let trip = Demo::new("replay");
    let report = trip.run(
        &[
            "practice",
            "dusk.rwv",
            "brief.json",
            "demo.json",
            "First trip",
        ],
        0,
    );
    assert_eq!(report["complete"], true);
    assert_eq!(report["accepted"], 3);
    assert_eq!(report["attempts"][1]["verdict"], "early");
    assert_eq!(report["camera"]["cues"][2]["tick"], 84);
    assert_eq!(report["camera"]["cues"][2]["fov_y"], 42.);
    let check = trip.run(
        &["check", "dusk.rwv", "First trip/camera.json", "brief.json"],
        0,
    );
    assert_eq!(check["assignment"]["subject"], 2148008960u64);
    let input = trip.read("First trip/inputs.json");
    trip.run(
        &[
            "practice",
            "dusk.rwv",
            "brief.json",
            "demo.json",
            "First trip",
        ],
        2,
    );
    assert_eq!(trip.read("First trip/inputs.json"), input);
    trip.run(
        &["reference", "source.json", "0", "0", "204", "other.rwv"],
        0,
    );
    trip.run(
        &[
            "practice",
            "other.rwv",
            "brief.json",
            "First trip/inputs.json",
        ],
        2,
    );
    fs::write(
        trip.0.join("brief.json"),
        [trip.read("brief.json"), vec![b' ']].concat(),
    )
    .unwrap();
    trip.run(
        &[
            "practice",
            "dusk.rwv",
            "brief.json",
            "First trip/inputs.json",
        ],
        2,
    );
    for f in ["dusk.rwv", "source.json", "brief.json", "demo.json"] {
        fs::remove_file(trip.0.join(f)).unwrap()
    }
    let replay = trip.run(
        &[
            "practice",
            "First trip/route.rwv",
            "First trip/brief.json",
            "First trip/inputs.json",
            "Second trip",
        ],
        0,
    );
    assert_eq!(replay, report);
    for f in [
        "route.rwv",
        "brief.json",
        "inputs.json",
        "camera.json",
        "session.json",
    ] {
        assert_eq!(
            trip.read(&format!("First trip/{f}")),
            trip.read(&format!("Second trip/{f}"))
        );
    }
}
#[test]
fn retain_partial_selection_and_reject_bad_inputs_before_creating_any_files() {
    let trip = Demo::new("partial");
    trip.write(
        "step.json",
        &json!({"version":1,"steps":[{"seek":6},{"subject":2148008960u64},"shutter"]}),
    );
    let miss = trip.run(
        &["practice", "dusk.rwv", "brief.json", "step.json", "Miss"],
        0,
    );
    assert_eq!(miss["attempts"][0]["verdict"], "motion");
    assert!(!trip.0.join("Miss/camera.json").exists());
    trip.write(
        "step.json",
        &json!({"version":1,"steps":["shutter","next"]}),
    );
    let partial = trip.run(
        &["practice", "dusk.rwv", "brief.json", "step.json", "Partial"],
        0,
    );
    assert_eq!(partial["complete"], false);
    assert_eq!(partial["accepted"], 1);
    assert_eq!(partial["verdict"], "ready");
    assert!(trip.0.join("Partial/camera.json").exists());
    for v in [
        json!({"version":1,"steps":["shutter",{"seek":1}]}),
        json!({"version":1,"steps":[{"subject":0}]}),
        json!({"version":1,"steps":["shoot"]}),
        json!({"version":1,"steps":vec!["next";2049]}),
        json!({"version":2,"steps":[]}),
        json!({"version":1,"steps":[],"seats":4}),
        json!([1, null, null, []]),
    ] {
        trip.write("step.json", &v);
        trip.run(
            &["practice", "dusk.rwv", "brief.json", "step.json", "Bad"],
            2,
        );
        assert!(!trip.0.join("Bad").exists());
    }
}
