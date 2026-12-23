use serde_json::Value;
use std::{
    env, fs,
    path::Path,
    process::{self, Command},
};
use taktvale_action::hunt::SAMPLE;

fn invoke(dir: &Path, args: &[&str], expect: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_taktvale-encounter"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(expect),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn deliver_without_source_and_leave_the_installed_product_intact_on_failure() {
    let dir = env::temp_dir().join(format!("tv-encounter-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let call = |args: &[&str], code| invoke(&dir, args, code);
    let schema = call(&["schema"], 0);
    assert_eq!(schema["max_product_bytes"], 7816);
    assert_eq!(schema["identity"], "index_blake3_256");
    let source = dir.join("source.json");
    let first = dir.join("original.tve");
    fs::write(&source, SAMPLE).unwrap();
    let original = call(&["cook", "source.json", "original.tve"], 0);
    let id = original["index_blake3_256"].as_str().unwrap();
    assert_eq!(
        id,
        "4ee1fd4e65098221f9a461432f07d6941fe94f2e635aee2e9c43f994f6f738ea"
    );
    assert_eq!(original["bytes"], 636);
    let saved = fs::read(&first).unwrap();
    let mut script = call(&["inspect", "original.tve", id], 0)["encounter"].take();
    let baseline = call(&["check", "source.json", "original.tve", id], 0);
    fs::remove_file(&source).unwrap();
    let report = call(&["run", "original.tve", id], 0);
    assert_eq!(report["trace"], baseline["trace"]);
    assert_eq!(report["summary"], baseline["summary"]);
    assert_eq!(report["summary"]["ticks"], 3600);
    assert_eq!(schema["format"], "TVENCT01");
    assert_eq!(&saved[..8], b"TVENCT01");
    assert!(taktvale_action::party::Timeline::load(&first).is_err());
    let tape_file = dir.join("prefix.tvh");
    assert_eq!(
        call(&["record", "original.tve", id, "3601", "prefix.tvh"], 2)["error"],
        "invalid_boundary"
    );
    assert!(!tape_file.exists());
    for t in [0, 530, 3600] {
        let export = call(
            &["record", "original.tve", id, &t.to_string(), "prefix.tvh"],
            0,
        );
        let bytes = fs::read(&tape_file).unwrap();
        assert_eq!(&bytes[..8], b"TVHUNT01");
        let digest = taktvale_encounter::identity(&bytes).unwrap();
        assert_eq!(
            taktvale_encounter::open(&bytes, digest).err(),
            Some("index_version")
        );
        let mut tape = taktvale_action::party::Timeline::load(&tape_file).unwrap();
        assert_eq!(tape.boundary(), t);
        assert_eq!(export["trace"], tape.digest());
        assert_eq!(export["complete"], t == 3600);
        while !tape.complete() {
            tape.commit(tape.hunt().scripted()).unwrap();
        }
        assert_eq!(report["trace"], tape.digest());
        assert_eq!(report["summary"], serde_json::json!(tape.summary()));
        fs::remove_file(&tape_file).unwrap();
    }

    script["boss"]["health"] = 1.into();
    fs::write(&source, serde_json::to_vec(&script).unwrap()).unwrap();
    assert_eq!(
        call(&["cook", "source.json", "original.tve"], 2)["error"],
        "output_exists"
    );
    assert_eq!(
        call(&["check", "source.json", "original.tve", id], 2)["error"],
        "source_mismatch"
    );
    let revised = call(
        &["recook", "source.json", "original.tve", id, "changed.tve"],
        0,
    );
    assert_eq!(revised["cook"]["encoded"], serde_json::json!(["encounter"]));
    let new_id = revised["index_blake3_256"].as_str().unwrap();
    assert_eq!(
        call(&["run", "changed.tve", id], 2)["error"],
        "index_digest"
    );
    let args = [
        "update",
        "original.tve",
        id,
        "changed.tve",
        new_id,
        "next.tve",
    ];
    let next = call(&args, 0);
    assert_eq!(next["read"]["update_bytes"], 368);
    assert_eq!(next["read"]["fetched"], serde_json::json!(["encounter"]));
    let mut changed = fs::read(dir.join("changed.tve")).unwrap();
    assert_eq!(changed, fs::read(dir.join("next.tve")).unwrap());
    fs::remove_file(dir.join("next.tve")).unwrap();
    changed[taktvale_encounter::INDEX_BYTES] ^= 1;
    fs::write(dir.join("changed.tve"), changed).unwrap();
    assert_eq!(call(&args, 2)["error"], "range_digest");
    assert!(!dir.join("next.tve").exists());
    assert_eq!(fs::read(&first).unwrap(), saved);
    for file in ["source.json", "original.tve", "changed.tve"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}
