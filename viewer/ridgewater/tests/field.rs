//! The observation and planning workflow also runs without a display or GPU.
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

struct Trip(PathBuf);
impl Trip {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("Ridgewater {name} {}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("plan.json"), taktvale_action::wilds::SAMPLE).unwrap();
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
