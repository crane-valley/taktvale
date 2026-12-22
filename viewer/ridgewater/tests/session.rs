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
        fs::write(trip.0.join("source.json"), taktvale_action::wilds::SAMPLE).unwrap();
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
