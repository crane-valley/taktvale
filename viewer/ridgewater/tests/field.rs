//! The observation and planning workflow also runs without a display or GPU.
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

struct Trip(PathBuf);
impl Trip {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("Ridgewater {name} {}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("plan.json"), taktvale_observer::wilds::SAMPLE).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str], code: i32) -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-ridgewater"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        let row: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result.status.code(), Some(code), "{args:?} {row}");
        if code != 0 {
            assert_eq!(row["ok"], false);
        }
        row
    }
    fn write(&self, name: &str, data: &Value) {
        fs::write(self.0.join(name), serde_json::to_vec(data).unwrap()).unwrap();
    }
    fn record(&self) -> Value {
        self.run(&["reference", "plan.json", "0", "0", "205", "trip.rwv"], 0)
    }
}
impl Drop for Trip {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn prepare_an_exact_observation_in_a_new_process_without_the_plan() {
    let trip = Trip::new("photos");
    let grant = trip.record();
    assert_eq!(grant["record"]["source"], "reference");
    assert_eq!(grant["record"]["views"], 36);
    trip.run(&["reference", "plan.json", "0", "0", "36", "trip.rwv"], 2);
    fs::remove_file(trip.0.join("plan.json")).unwrap();
    let result = trip.run(&["inspect", "trip.rwv"], 0);
    let checked = trip.run(&["verify", "trip.rwv"], 0);
    assert_eq!(result["sha256"], grant["sha256"]);
    assert_eq!(result["verified_against_plan"], false);
    assert_eq!(checked["verified_against_plan"], true);
    assert_eq!(checked["ticks"][35], 205);
    trip.run(&["scout", "trip.rwv", "204"], 0);
    trip.run(&["scout", "trip.rwv", "203"], 2);
    let list = trip.run(&["scout", "trip.rwv", "108"], 0);
    let deer = list["nearby"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == 2148008960u64)
        .unwrap();
    assert_eq!(deer["kind"], "hart");
    assert_eq!(deer["motion"], "flee");
    let mut plan = trip.run(&["track", "trip.rwv", "2148008960", "12,108,205"], 0);
    assert_eq!(grant["record"]["history_sha256"], plan["history_sha256"]);
    trip.write("camera.json", &plan);
    let original = trip.run(&["check", "trip.rwv", "camera.json"], 0);
    assert!(original["frames"][0]["world_vertices"].as_u64().unwrap() > 100_000);
    assert_eq!(original["frames"][1]["subject"]["at"], deer["at"]);
    assert_eq!(original["frames"][2]["tick"], 205);
    assert!(
        original["frames"]
            .as_array()
            .unwrap()
            .iter()
            .all(|shot| shot["framing"]["inside"] == true)
    );
    plan["cues"][1]["fov_y"] = json!(48);
    trip.write("edit.json", &plan);
    let next = trip.run(&["check", "trip.rwv", "edit.json"], 0);
    let before = &original["frames"][1];
    let after = &next["frames"][1];
    assert_ne!(before["lens"]["focal"], after["lens"]["focal"]);
    assert_eq!(before["subject"], after["subject"]);
    assert_eq!(original["frames"][0], next["frames"][0]);
    assert_eq!(original["frames"][2], next["frames"][2]);
    assert_eq!(original["record"], next["record"]);
    assert_eq!(trip.run(&["check", "trip.rwv", "camera.json"], 0), original);
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        trip.run(&["photo", "trip.rwv", "camera.json", "unsupported"], 2);
        assert!(!trip.0.join("unsupported").exists());
    }
}

#[test]
fn reject_wrong_route_missing_subject_and_invalid_cameras_before_output() {
    let trip = Trip::new("invalid");
    trip.record();
    for (id, ticks) in [
        ("0", "12"),
        ("4", "12"),
        ("1", "25"),
        ("1", "12,12"),
        ("1", "205,0"),
        ("1", "0,6,12,18,24,30,36,42,48"),
    ] {
        trip.run(&["track", "trip.rwv", id, ticks], 2);
    }
    let plan = trip.run(&["track", "trip.rwv", "1", "12"], 0);
    trip.write("valid.json", &plan);
    trip.run(&["reference", "plan.json", "0", "6", "205", "other.rwv"], 0);
    trip.run(&["check", "other.rwv", "valid.json"], 2);
    for (key, new) in [
        ("/version", json!(2)),
        ("/samples", json!(2)),
        ("/size", json!([1281, 720])),
        ("/lighting/toward_sun", json!([0, 0, 0])),
        ("/wind/seed", json!(-1)),
        ("/cues/0/eye_m", json!([2, -3, 0])),
        ("/cues/0/aim_m", json!([70, 3, 0])),
        ("/cues/0/tick", json!(11)),
        ("/cues/0/subject", json!(0)),
        ("/cues/0/fov_y", json!(101)),
        ("/cues", json!([])),
    ] {
        let mut invalid = plan.clone();
        *invalid.pointer_mut(key).unwrap() = new;
        trip.write("invalid.json", &invalid);
        trip.run(&["check", "trip.rwv", "invalid.json"], 2);
        trip.run(&["photo", "trip.rwv", "invalid.json", "unpublished"], 2);
        assert!(!trip.0.join("unpublished").exists());
    }
    let mut packet = fs::read(trip.0.join("trip.rwv")).unwrap();
    packet[19] ^= 1;
    fs::write(trip.0.join("damaged.rwv"), packet).unwrap();
    trip.run(&["verify", "damaged.rwv"], 2);
}

fn assignment() -> Value {
    serde_json::from_str(include_str!("../examples/river-bank.json")).unwrap()
}
#[test]
fn compose_and_check_the_assignment_without_an_actor_id() {
    let trip = Trip::new("dusk brief");
    trip.record();
    trip.write("brief.json", &assignment());
    let camera = trip.run(&["compose", "trip.rwv", "brief.json"], 0);
    let direct = trip.run(
        &["track", "trip.rwv", "2148008960", "0,12,36,108,138,205"],
        0,
    );
    assert_eq!(camera, direct);
    trip.write("camera.json", &camera);
    let check = trip.run(&["check", "trip.rwv", "camera.json", "brief.json"], 0);
    let result = &check["assignment"];
    assert_eq!(result["subject"], 2148008960u64);
    assert_eq!(result["matched"][3], json!({"tick":108,"motion":"flee"}));
    let mut offscreen = camera.clone();
    offscreen["cues"][1]["aim_m"] = json!([0, 3.95, 0]);
    offscreen["cues"][1]["fov_y"] = json!(12);
    trip.write("other.json", &offscreen);
    let outside = trip.run(&["check", "trip.rwv", "other.json", "brief.json"], 2);
    assert!(outside["error"].as_str().unwrap().contains("/shots/1"));
    let mut replacement = camera;
    replacement["cues"][2]["subject"] = json!(1);
    replacement["cues"][2]["eye_m"] = json!([1, 7, 1]);
    trip.write("other.json", &replacement);
    let changed = trip.run(&["check", "trip.rwv", "other.json", "brief.json"], 2);
    assert!(changed["error"].as_str().unwrap().contains("/shots/2"));
}
#[test]
fn diagnose_unsatisfied_and_invalid_assignments() {
    let trip = Trip::new("bad brief");
    trip.record();
    let mut short = assignment();
    short["shots"][5]["from"] = json!(206);
    trip.write("brief.json", &short);
    let error = trip.run(&["compose", "trip.rwv", "brief.json"], 2);
    assert!(error["error"].as_str().unwrap().contains("prefix 5 of 6"));
    for (key, new) in [
        ("version", json!(2)),
        ("unknown", json!("hart")),
        ("radius_m", json!(0)),
        ("radius_m", json!(38)),
        ("kind", json!("badger")),
        ("subject", json!(1)),
        ("min_gap_ticks", json!(0)),
        ("min_gap_ticks", json!(500)),
        ("shots", json!([])),
        ("shots", json!([{"motion":"walk","from":25,"through":24}])),
        ("shots", json!([{"motion":"walk","through":36001}])),
        ("shots", json!([{"motion":"walk","through":0,"from":0}])),
        ("shots", json!([{"motion":"fly"}])),
        ("shots", json!([{"motion":"walk","until":60}])),
        ("shots", json!([["rest", null, null]])),
    ] {
        let mut next = assignment();
        next[key] = new;
        trip.write("brief.json", &next);
        trip.run(&["compose", "trip.rwv", "brief.json"], 2);
    }
}
