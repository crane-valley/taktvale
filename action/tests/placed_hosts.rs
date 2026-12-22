//! Exercise the installed party entry point with real loopback guest processes.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use taktvale_action::{
    frontier::{
        Journal, Mission, SAMPLE,
        crew::{Placement, Recording},
        world::{MAX_WORLD_SAVE, WorldSave},
    },
    space3::{Position, WorldAnchor, WorldTick},
};

struct Lab(PathBuf);

impl Lab {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("taktvale-placed-{}-{tag}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn run(&self, args: &[&str], success: bool) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .arg("frontier")
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            success,
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if !success {
            assert!(output.stdout.is_empty());
            return Value::Null;
        }
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn read(&self, name: impl AsRef<Path>) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const FIRST: u64 = (1_u64 << 53) - 5;

fn seed() -> Recording {
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.ticks = 68;
    let placement = Placement {
        anchor: WorldAnchor::new(
            Position::from_parts([-2_000_000_000, 0, 2_000_000_000], [262143, 0, 1]).unwrap(),
        ),
        first_tick: WorldTick(FIRST),
    };
    Recording::capture(Journal::new(mission).unwrap(), Some(placement)).unwrap()
}

#[test]
fn four_seats_rejoin_then_export_and_extend_the_same_prefix() {
    let lab = Lab::new("party");
    let seed = seed();
    let end = seed.scripted_end().unwrap();
    let finish = serde_json::to_vec(&end).unwrap();
    let expected = WorldSave::read(&finish).unwrap().summary();
    fs::write(lab.0.join("seed.json"), serde_json::to_vec(&seed).unwrap()).unwrap();
    let created = lab.run(&["create", "river", "--resume", "seed.json"], true);
    assert_eq!(created["world"]["first_tick"], FIRST.to_string());
    let before = lab.run(&["advance", "river", "5"], true);
    assert_eq!(before["world"]["world_tick"], (FIRST + 5).to_string());
    let report = lab.run(
        &[
            "lab",
            "dedicated",
            "4",
            "crew",
            "--gap",
            "3",
            "13",
            "39",
            "--world",
            "river",
        ],
        true,
    );
    assert_eq!(report["world"], expected);
    assert_eq!(report["offline_match"], true);
    assert_eq!(report["traffic"]["catchup"], 26);
    assert_eq!(report["traffic"]["receipts"], 4);
    assert_eq!(report["guests"].as_array().unwrap().len(), 5);
    for result in report["guests"].as_array().unwrap() {
        let tick = result["tick"].as_u64().unwrap();
        assert_eq!(result["world"]["world_tick"], (FIRST + tick).to_string());
    }
    assert_eq!(lab.read("crew/save.json"), finish);
    let left = WorldSave::read(&lab.read("crew/left.json")).unwrap();
    assert_eq!(left.verify().unwrap().world_tick().0, FIRST + 13);
    assert_eq!(lab.run(&["inspect", "river"], true)["world"], expected);
    lab.run(&["create", "recovered", "--resume", "crew/left.json"], true);
    for count in [55, 0] {
        let row = lab.run(&["append", "recovered", "crew/save.json"], true);
        assert_eq!(row["committed"], count);
        assert_eq!(row["world"], expected);
    }
    lab.run(&["export", "recovered", "final.json"], true);
    assert_eq!(lab.read("final.json"), finish);
}

#[test]
fn reject_partial_or_modified_envelopes_without_creating_a_world() {
    let lab = Lab::new("invalid");
    let placed = serde_json::to_value(seed()).unwrap();
    let mut bad = placed.clone();
    bad["first_tick"] = Value::from("1");
    let mut mixed = placed["expedition"].clone();
    mixed["anchor"] = placed["anchor"].clone();
    for bytes in [
        serde_json::to_vec(&bad).unwrap(),
        serde_json::to_vec(&mixed).unwrap(),
        serde_json::to_vec(&serde_json::json!({"world_save": placed})).unwrap(),
        vec![b' '; MAX_WORLD_SAVE + 1],
    ] {
        fs::write(lab.0.join("bad.json"), bytes).unwrap();
        lab.run(&["create", "reject", "--resume", "bad.json"], false);
        assert!(!lab.0.join("reject").exists());
    }
    let local = serde_json::to_vec(seed().local()).unwrap();
    fs::write(lab.0.join("plain.json"), &local).unwrap();
    let plain = lab.run(&["create", "plain", "--resume", "plain.json"], true);
    assert!(plain.get("world").is_none());
    assert_eq!(lab.read("plain/start.json"), local);
    lab.run(&["export", "plain", "unchanged.json"], true);
    assert_eq!(lab.read("unchanged.json"), local);
}
