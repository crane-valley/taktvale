use serde_json::{Value, json};
use std::{env, fs, path::Path, process::Command};
use taktvale_expedition::wilds::{Plan, SAMPLE, World};

#[test]
fn stop_on_the_ridge_and_resume_both_frozen_and_active_herds() {
    let root = env::temp_dir().join(format!("wilds cli {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let call = |args: &[&str], success| -> Value {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .current_dir(&root)
            .args([
                "wilds",
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("expedition/content/ridgewater.json")
                    .to_str()
                    .unwrap(),
            ])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), success, "{args:?}");
        let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(reply["ok"], success);
        reply
    };
    let a = call(&["save", "512", "Outpost"], true);
    let tip = a["tip"].as_str().unwrap();
    let old = call(&["inspect", "Outpost"], true);
    assert_eq!(old["tip"], tip);
    assert_eq!(old["replayed_animal_steps"], 0);
    assert_eq!(old["pages"]["verified_on_load"], old["pages"]["bytes"]);
    call(&["region", "-8192", "0", "Outpost"], false);
    assert_eq!(
        call(&["region", "-2", "0", "Outpost"], true)["region"]["active"],
        false
    );
    let args = ["advance", tip, "1024", "Outpost"];
    let b = call(&args, true);
    assert_eq!(b["traffic"]["wakes_from_save"], 5);
    assert_eq!(b["traffic"]["wake_bytes_read"], 1320);
    assert_eq!(b["pages"]["bytes"], 11088);
    assert_eq!(b["steps"], 373824);
    assert_eq!(call(&args, true)["replayed_commit"], true);
    call(&["advance", tip, "1023", "Outpost"], false);
    let checked = call(&["check", "Outpost"], true);
    assert_eq!(checked["state"], b["state"]);
    assert_eq!(checked["replayed_animal_steps"], 784392);
    let mut world = World::new(Plan::read(SAMPLE.as_bytes()).unwrap()).unwrap();
    world.advance_to(1024).unwrap();
    assert_eq!(checked["state"]["digest"], world.digest());
    let group = call(&["region", "-2", "0", "Outpost"], true);
    assert_eq!(
        group["region"]["animals"],
        json!(world.animals([-2, 0]).unwrap())
    );
    assert_eq!(group["tip"], b["tip"]);
    fs::remove_dir_all(root).unwrap();
}
