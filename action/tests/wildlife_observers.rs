//! Start independent observer processes with no access to the host directory argument.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
};
use taktvale_action::wilds::{Kind, Plan, SAMPLE, World};

struct Project(PathBuf);

impl Project {
    fn new(label: &str) -> Self {
        let dir = env::temp_dir().join(format!("wild observers {label} {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("trail.json"), SAMPLE).unwrap();
        Self(dir)
    }
    fn call(&self, args: &[&str], ok: bool) -> Value {
        let result = command(&self.0, args).output().unwrap();
        let v: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(v["ok"], ok, "{args:?} {v}");
        assert_eq!(result.status.success(), ok, "{v}");
        v
    }
    fn spawn(&self, args: &[&str]) -> Server {
        let mut child = command(&self.0, args)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = BufReader::new(child.stdout.take().unwrap());
        Server { child, input }
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_taktvale-party"));
    cmd.current_dir(dir)
        .args(["wilds", "trail.json"])
        .args(args);
    cmd
}
struct Server {
    child: Child,
    input: BufReader<ChildStdout>,
}
impl Server {
    fn row(&mut self) -> Value {
        let mut line = String::new();
        self.input.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
    fn port(&mut self) -> String {
        let event = self.row();
        assert_eq!(event["event"], "listening", "{event}");
        let port = event["port"].as_u64().unwrap();
        assert!((1..65536).contains(&port));
        port.to_string()
    }
    fn finish(mut self, ok: bool) -> Value {
        let result = self.row();
        assert_eq!(result["ok"], ok, "{result}");
        assert_eq!(self.child.wait().unwrap().success(), ok);
        result
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn submit_two_observer_histories_recover_one_baseline_and_resume_from_disk() {
    let host = Project::new("stream");
    let clients = Project::new("followers");
    let start = host.call(&["save", "0", "Valley"], true);
    let tip = start["tip"].as_str().unwrap();
    let args = ["broadcast", tip, "205", "Valley", "0", "3,0"];
    let mut server = host.spawn(&args);
    let port = server.port();
    let first = clients.spawn(&["follow", tip, &port, "3", "--track", "4"]);
    let tour = clients.call(
        &[
            "follow",
            tip,
            &port,
            "0",
            "--track",
            "2148008960",
            "--forget-after",
            "6",
            "--record",
            "Hart Watch.rwv",
        ],
        true,
    );
    let other = first.finish(true);
    let saved = server.finish(true);
    for (i, client) in [&tour, &other].into_iter().enumerate() {
        let observer = &saved["observers"][i];
        assert_eq!(observer["slot"], client["slot"]);
        assert_eq!(observer["commit_sent"], true);
        assert_eq!(observer["history_sha256"], client["history_sha256"]);
        assert_eq!(observer["traffic"], client["traffic"]);
        assert_eq!(observer["traffic"]["confirmed"], 36);
        assert_eq!(client["tip"], saved["tip"]);
        assert_eq!(client["samples"].as_array().unwrap().len(), 36);
        assert_eq!(client["samples"][35]["tick"], 205);
    }
    let data = fs::read(clients.0.join("Hart Watch.rwv")).unwrap();
    assert_eq!(tour["recorded_bytes"], data.len());
    use taktvale_action::wilds::network::record::{self, Recording};
    let received = Recording::read(&data).unwrap();
    received.verify().unwrap();
    let info = received.summary();
    assert_eq!(info["history_sha256"], tour["history_sha256"]);
    assert_eq!(info["source"], "received");
    assert_eq!(info["publication"]["start_tip"], tip);
    assert_eq!(info["publication"]["stop_tip"], saved["tip"]);
    assert_eq!(info["full"], 5);
    let baseline =
        Recording::read(&record::reference(received.plan().clone(), 0, 0, 205).unwrap()).unwrap();
    assert_eq!(baseline.summary()["full"], 4);
    assert_eq!(baseline.views(), received.views());
    assert_eq!(baseline.summary()["history_sha256"], info["history_sha256"]);
    clients.call(
        &["follow", tip, &port, "0", "--record", "Hart Watch.rwv"],
        false,
    );
    assert_eq!(fs::read(clients.0.join("Hart Watch.rwv")).unwrap(), data);
    assert_eq!(tour["traffic"]["requests"], 1);
    assert_eq!(other["traffic"]["requests"], 0);
    let mut oracle = World::new(Plan::read(SAMPLE.as_bytes()).unwrap()).unwrap();
    for (i, sample) in tour["samples"].as_array().unwrap().iter().enumerate() {
        let tick = (i as u32 * 6).min(205);
        assert_eq!(sample["tick"], tick);
        oracle.advance_to(tick).unwrap();
        let found = taktvale_action::wilds::feed::View::sample(&oracle, 0)
            .unwrap()
            .into_actors()
            .into_iter()
            .find(|a| a.body.id == 2148008960);
        let expected = found.map(|actor| {
            assert_ne!(actor.body.kind, Kind::Traveller);
            json!({
                "at":actor.at,
                "heading":actor.body.heading,
                "kind":actor.body.kind,
                "motion":actor.body.motion
            })
        });
        assert_eq!(sample["visible"], json!(expected));
    }
    assert_eq!(saved["state"]["digest"], oracle.digest());
    let retry = host.call(&args, true);
    assert_eq!(retry["replayed_commit"], true);
    assert_eq!(retry["observers"], json!([]));
    let tip = saved["tip"].as_str().unwrap();
    let mut resumed = host.spawn(&["broadcast", tip, "1024", "Valley", "0", "0"]);
    let port = resumed.port();
    let observer = clients.call(&["follow", tip, &port, "0"], true);
    let final_state = resumed.finish(true);
    assert_eq!(observer["from"], 205);
    assert_eq!(observer["tip"], final_state["tip"]);
    assert_eq!(
        host.call(&["check", "Valley"], true)["state"],
        final_state["state"]
    );
    assert!(!clients.0.join("Valley").exists());
}

#[test]
fn reject_wrong_pins_and_slots_without_changing_the_saved_world() {
    let lab = Project::new("mismatch");
    let first = lab.call(&["save", "19", "Camp"], true);
    let tip = first["tip"].as_str().unwrap();
    for slots in ["0,0", "1,5", "", "255"] {
        lab.call(&["broadcast", tip, "27", "Camp", "0", slots], false);
    }
    lab.call(&["broadcast", tip, "18", "Camp", "0", "0"], false);
    lab.call(&["follow", tip, "0", "0"], false);
    lab.call(
        &["follow", tip, "0", "0", "--track", "1", "--track", "2"],
        false,
    );
    let mut stream = lab.spawn(&["broadcast", tip, "27", "Camp", "0", "0"]);
    let port = stream.port();
    lab.call(
        &[
            "follow",
            &"0".repeat(64),
            &port,
            "0",
            "--record",
            "invalid.rwv",
        ],
        false,
    );
    assert!(!lab.0.join("invalid.rwv").exists());
    stream.finish(false);
    assert_eq!(lab.call(&["inspect", "Camp"], true)["tip"], tip);
    let mut stream = lab.spawn(&["broadcast", tip, "27", "Camp", "0", "0"]);
    let port = stream.port();
    lab.call(&["follow", tip, &port, "3"], false);
    stream.finish(false);
    assert_eq!(lab.call(&["check", "Camp"], true)["state"], first["state"]);
}
