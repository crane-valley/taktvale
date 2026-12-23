use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::SystemTime,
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
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("taktvale-world-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    Lab(root)
}

#[test]
fn a_brief_can_seed_a_playable_snapshot_without_an_intermediate_plan() {
    use taktvale_action::camp::brief::Brief;
    let lab = fresh();
    let source = include_bytes!("../examples/copper-quay.json");
    let expected = Brief::read(source).unwrap().compose().unwrap();
    fs::write(lab.0.join("quay"), source).unwrap();
    let init = lab.run(&["upgrade", "--brief", "quay", "world"], "", true);
    assert_eq!(init["world"]["state"], expected.state);
    assert_eq!(init["cursor"], expected.plan.inputs.len());
    lab.run(&["upgrade", "--brief", "quay", "world"], "", false);
    fs::write(lab.0.join("bad"), b"{}").unwrap();
    lab.run(&["upgrade", "--brief", "bad", "empty"], "", false);
    assert!(!lab.0.join("empty").exists());
    let closed = lab.run(&["inspect", "world"], "", true);
    assert_eq!(init["tip"], closed["tip"]);
}

#[test]
fn published_cli_keeps_one_receipt_and_reproduces_transfer_bytes() {
    let lab = fresh();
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
    let tip = copy["tip"].as_str().unwrap();
    lab.run(&["apply", "destination", tip], r#"{"advance":0}"#, false);
    let ack = lab.run(&["notify", "destination", tip, "2"], "", true);
    assert_eq!(ack["acknowledgements"], 2);
    lab.run(&["run", "destination", "64", "--sample"], "", false);
    lab.run(&["run", "source", "64", "--sample"], "", true);
    let done = lab.run(&["inspect", "source"], "", true);
    assert_eq!(done["cursor"], 64);
    assert_eq!(done["ordinal"], 93);
    lab.run(&["export", "source", "finished"], "", true);
    lab.run(&["export", "destination", "finished"], "", false);
    let data = fs::read(lab.0.join("finished")).unwrap();
    assert_eq!(data.len(), 11816);
    assert_eq!(
        format!("{:x}", Sha256::digest(data)),
        "4942cbadef2e74a1a4b00334c787668ed47ba2d168e3c6cc3a6908786ac38331"
    );
    fs::write(lab.0.join("plan"), taktvale_action::camp::SAMPLE).unwrap();
    let upgraded = lab.run(&["upgrade", "plan", "upgraded"], "", true);
    assert_eq!(upgraded["tip"], done["tip"]);
}
