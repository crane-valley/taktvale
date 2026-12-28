#[path = "../src/publication/faults/history.rs"]
mod history;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

struct Lab(PathBuf);
impl Lab {
    fn run(&self, args: &[&str], input: &str, ok: bool) -> Value {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_taktvale-camp"))
            .current_dir(&self.0)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if !input.is_empty() {
            cmd.stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
        }
        let result = cmd.wait_with_output().unwrap();
        assert_eq!(result.status.success(), ok, "{args:?} {result:?}");
        if ok {
            assert!(result.stderr.is_empty());
            serde_json::from_slice(&result.stdout).unwrap()
        } else {
            assert!(result.stdout.is_empty());
            let reply: Value = serde_json::from_slice(&result.stderr).unwrap();
            assert!(reply["error"].is_string());
            reply
        }
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fresh() -> Lab {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("taktvale-world-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    Lab(root)
}

const QUAY: &[u8] = include_bytes!("../examples/copper-quay.json");

fn seed_quay(lab: &Lab, source: &str, world: &str) -> &'static Value {
    // Publish once through the CLI. After the child exits, the first caller
    // keeps its own world and the others get independent copies of every file.
    static SEED: OnceLock<(history::Contents, Value)> = OnceLock::new();
    fs::write(lab.0.join(source), QUAY).unwrap();
    let path = lab.0.join(world);
    let mut created = false;
    let (files, init) = SEED.get_or_init(|| {
        let init = lab.run(&["upgrade", "--brief", source, world], "", true);
        created = true;
        (history::contents(&path), init)
    });
    if !created {
        files.restore(&path);
        assert_eq!(history::contents(&path), *files);
    }
    init
}

#[test]
fn a_brief_can_seed_a_playable_snapshot_without_an_intermediate_plan() {
    use taktvale_action::camp::brief::Brief;
    let lab = fresh();
    let expected = Brief::read(QUAY).unwrap().compose().unwrap();
    let init = seed_quay(&lab, "quay", "world");
    assert_eq!(init["world"]["state"], expected.state);
    assert_eq!(init["cursor"], expected.plan.inputs.len());
    lab.run(&["upgrade", "--brief", "quay", "world"], "", false);
    fs::write(lab.0.join("bad"), b"{}").unwrap();
    lab.run(&["upgrade", "--brief", "bad", "empty"], "", false);
    assert!(!lab.0.join("empty").exists());
    let closed = lab.run(&["inspect", "world"], "", true);
    assert_eq!(init["tip"], closed["tip"]);
}

fn cross_seam(lab: &Lab) -> Value {
    let start = lab.run(&["create", "source", "--sample"], "", true);
    let checkpoint = lab.run(&["run", "source", "8", "--sample"], "", true);
    assert_eq!(checkpoint["world"]["orders"][0]["waiting"], 2);
    let activate = r#"{"set":{"chunk":1,"mode":"active"}}"#;
    let tip = start["tip"].as_str().unwrap();
    lab.run(&["apply", "source", tip], activate, false);
    let tip = checkpoint["tip"].as_str().unwrap();
    let result = lab.run(&["apply", "source", tip], activate, true);
    assert_eq!(result["reply"]["receipts"].as_array().unwrap().len(), 2);
    lab.run(&["apply", "source", tip], activate, false);
    let receipt = lab.run(&["lookup", "source", "1", "1", "3"], "", true);
    assert_eq!(receipt["receipt"]["to"], serde_json::json!([258, 254]));
    lab.run(&["export", "source", "crossed"], "", true);
    let copy = lab.run(&["import", "crossed", "destination"], "", true);
    assert_eq!(copy["tip"], receipt["tip"]);
    copy
}

fn check_destination(lab: &Lab, copy: &Value) {
    let tip = copy["tip"].as_str().unwrap();
    lab.run(&["apply", "destination", tip], r#"{"advance":0}"#, false);
    let ack = lab.run(&["notify", "destination", tip, "2"], "", true);
    assert_eq!(ack["acknowledgements"], 2);
    lab.run(&["run", "destination", "64", "--sample"], "", false);
}

#[test]
fn published_cli_keeps_one_receipt_and_reproduces_transfer_bytes() {
    let lab = fresh();
    fs::write(lab.0.join("plan"), taktvale_action::camp::SAMPLE).unwrap();
    let (upgraded, done) = thread::scope(|scope| {
        let upgrade = scope.spawn(|| lab.run(&["upgrade", "plan", "upgraded"], "", true));
        let copy = cross_seam(&lab);
        let finish = scope.spawn(|| lab.run(&["run", "source", "64", "--sample"], "", true));
        check_destination(&lab, &copy);
        finish.join().unwrap();
        let done = lab.run(&["inspect", "source"], "", true);
        assert_eq!(done["cursor"], 64);
        assert_eq!(done["ordinal"], 93);
        lab.run(&["export", "source", "finished"], "", true);
        (upgrade.join().unwrap(), done)
    });
    lab.run(&["export", "destination", "finished"], "", false);
    let data = fs::read(lab.0.join("finished")).unwrap();
    assert_eq!(data.len(), 11816);
    assert_eq!(
        format!("{:x}", Sha256::digest(data)),
        "4942cbadef2e74a1a4b00334c787668ed47ba2d168e3c6cc3a6908786ac38331"
    );
    assert_eq!(upgraded["tip"], done["tip"]);
}

#[test]
fn preview_pins_both_source_and_instructions_and_never_edits_the_original() {
    use serde_json::json;
    let lab = fresh();
    let lodge = include_bytes!("../examples/quay-lodge.json");
    fs::write(lab.0.join("lodge"), lodge).unwrap();
    let start = seed_quay(&lab, "start", "first");
    let preview = lab.run(&["extend", "first", "lodge"], "", true);
    let key = preview["preview_id"].as_str().unwrap();
    let build = |dest: &str, ok: bool| {
        lab.run(
            &["extend", "first", "lodge", "--publish", key, dest],
            "",
            ok,
        )
    };
    assert_eq!(preview["tip"], start["tip"]);
    assert_eq!(
        preview["after"]["buildings"][0]["stock"],
        json!([4, 0, 2, 0, 0])
    );
    assert_eq!(preview["names"]["lodge"], 10002);
    build("first/subdir", false);
    assert!(!lab.0.join("first/subdir").exists());
    let mut changed = serde_json::from_slice::<Value>(lodge).unwrap();
    changed["steps"][0]["build"]["name"] = json!("newname");
    fs::write(lab.0.join("lodge"), changed.to_string()).unwrap();
    build("different", false);
    assert!(!lab.0.join("different").exists());
    fs::write(lab.0.join("lodge"), lodge).unwrap();
    let done = build("fork", true);
    assert_eq!(done["world"]["state"], preview["after"]["state"]);
    assert_eq!(done["tip"], preview["next_tip"]);
    build("fork", false);
    assert_eq!(
        lab.run(&["inspect", "first"], "", true)["tip"],
        start["tip"]
    );
    lab.run(
        &["apply", "first", start["tip"].as_str().unwrap()],
        r#"{"advance":1}"#,
        true,
    );
    build("expired", false);
    assert!(!lab.0.join("expired").exists());
    let repeat = lab.run(&["extend", "fork", "lodge"], "", false);
    assert_eq!(repeat["error"], "extension_blocked");
    assert_eq!(
        repeat["problem"]["cause"]["missing"],
        json!([0, 2, 0, 0, 0])
    );
}

#[test]
fn a_stocked_warehouse_can_feed_a_recipe_and_a_named_transfer() {
    use serde_json::json;
    let lab = fresh();
    seed_quay(&lab, "entry", "start");
    let request = json!({"version":1,"supply":{"storehouse":10000},"steps":[
        {"stock":{"player":1,"item":"board","count":3}},
        {"give":{"player":1,"to":"building10000","item":"board","count":3}},
        {"take":{"player":2,"from":"building10000","item":"board","count":1}}
    ]});
    fs::write(lab.0.join("task"), request.to_string()).unwrap();
    let p = lab.run(&["extend", "start", "task"], "", true);
    assert_eq!(p["after"]["buildings"][0]["stock"], json!([2, 2, 2, 2, 0]));
    assert_eq!(p["after"]["players"][1]["pack"][3], 1);
    assert_eq!(p["after"]["ledger"]["balanced"], true);
    for (key, bad) in [
        ("map", json!(null)),
        ("steps", json!([])),
        ("version", json!(2)),
        ("supply", json!("wild")),
        ("supply", json!({"gather":null})),
        ("supply", json!({"storehouse":10000,"other":10001})),
        ("supply", json!({"storehouse":9999})),
        ("supply", json!({"storehouse":10064})),
    ] {
        let mut wrong = request.clone();
        wrong[key] = bad;
        fs::write(lab.0.join("task"), wrong.to_string()).unwrap();
        lab.run(&["extend", "start", "task"], "", false);
    }
}
