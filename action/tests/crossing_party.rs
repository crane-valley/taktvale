//! Independent localhost peers for the Crossing CLI.
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use taktvale_action::crossing::{Action, CEDAR, HEARTH, Live, Mission, Outcome, SAMPLE, Take};

const TIMEOUT: Duration = Duration::from_secs(10);
static TEST_ID: AtomicU64 = AtomicU64::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = TEST_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("crossing-party-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("plan.json"), SAMPLE).unwrap();
        Self(root)
    }

    fn file(&self, name: &str, value: &Value) {
        fs::write(self.0.join(name), serde_json::to_vec(value).unwrap()).unwrap();
    }

    fn take(&self, name: &str) -> Take {
        Take::read(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }

    fn spawn(&self, source: &str, args: &[&str]) -> Process {
        let mut child = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .current_dir(&self.0)
            .args(["crossing", source])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Process {
            child,
            lines,
            reader: Some(reader),
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Process {
    child: Child,
    lines: Receiver<io::Result<String>>,
    reader: Option<JoinHandle<()>>,
}

impl Process {
    fn row(&self) -> Value {
        let line = self
            .lines
            .recv_timeout(TIMEOUT)
            .expect("Timed out reading crossing output")
            .expect("Read crossing output");
        let data: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(data["version"], 1);
        data
    }

    fn listening(&self) -> String {
        let row = self.row();
        assert_eq!(row["event"], "listening", "{row}");
        let port = row["port"].as_u64().expect("Listening port");
        assert!((1..=u64::from(u16::MAX)).contains(&port));
        port.to_string()
    }

    fn finish(&mut self, success: bool) -> Value {
        let result = self.row();
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.success(), success, "{status}: {result}");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Crossing child did not exit: {result}"
            );
            thread::sleep(Duration::from_millis(10));
        }
        if !success {
            assert_eq!(result["ok"], false);
            assert_eq!(result["error"], "crossing");
        }
        result
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[test]
fn both_host_modes_resume_the_hearth_take_and_accept_guest_orders() {
    let p = Project::new();
    let mission = Mission::read(HEARTH.as_bytes()).unwrap();
    let mut oracle = Live::new(&mission).unwrap();
    oracle.guide_to(98).unwrap();
    let checkpoint = oracle.capture().unwrap();
    p.file("start.json", &checkpoint);
    p.file(
        "orders.json",
        &json!([
            {"tick":98,"action":"wait"}, {"tick":130,"action":"tend"}
        ]),
    );
    while oracle.tick() < 175 {
        let action = match oracle.tick() {
            98 => Some(Action::Wait),
            130 => Some(Action::Tend),
            _ => None,
        };
        oracle.control([None, None, None, action]).unwrap();
    }
    let expected = oracle.capture().unwrap();
    for role in ["player", "dedicated"] {
        let host_file = format!("{role}-host.json");
        let guest_file = format!("{role}-guest.json");
        let mut host = p.spawn(
            "start.json",
            &[
                "serve", role, "0", "4", "--resume", "--stop", "175", "--save", &host_file,
            ],
        );
        let port = host.listening();
        let mut guest = p.spawn(
            "start.json",
            &[
                "join",
                &port,
                "4",
                "--resume",
                "--orders",
                "orders.json",
                "--save",
                &guest_file,
            ],
        );
        let joined = guest.finish(true);
        let hosted = host.finish(true);
        assert_eq!(hosted["role"], role);
        assert_eq!(joined["role"], "guest");
        assert_eq!(joined["seat"], 4);
        assert_eq!(hosted["start"], 98);
        assert_eq!(hosted["end"], 175);
        let summary = oracle.summary().unwrap();
        assert_eq!(hosted["replay"], summary);
        assert_eq!(joined["replay"], summary);
        let saved = fs::read(p.0.join(&host_file)).unwrap();
        assert_eq!(saved, fs::read(p.0.join(&guest_file)).unwrap());
        assert_eq!(saved, serde_json::to_vec(&expected).unwrap());
        let take = p.take(&guest_file);
        assert_eq!(
            &take.inputs()[..98],
            Take::read(&serde_json::to_vec(&checkpoint).unwrap())
                .unwrap()
                .inputs()
        );
        assert_eq!(take.inputs()[98][3], Action::Wait);
        assert_eq!(take.inputs()[130][3], Action::Tend);
        let mut before = take.at(130).unwrap();
        let turn = before.step(take.inputs()[130]).unwrap();
        assert_eq!(turn.frame.tick, 130);
        assert!(turn.frame.commands.iter().any(|c| c.seat == 4
            && matches!(
                c.outcome,
                Outcome::Tended {
                    burn_until: 190,
                    ..
                }
            )));
    }
}

#[test]
fn paced_player_host_can_override_locally_and_keep_the_guest_in_sync() {
    let p = Project::new();
    p.file("host-orders.json", &json!([{"tick":7,"action":"wait"}]));
    let mut host = p.spawn(
        "plan.json",
        &[
            "serve",
            "player",
            "0",
            "2",
            "--start",
            "7",
            "--stop",
            "8",
            "--rate",
            "30",
            "--orders",
            "host-orders.json",
            "--save",
            "host.json",
        ],
    );
    let port = host.listening();
    let mut guest = p.spawn(
        "plan.json",
        &["join", &port, "2", "--start", "7", "--save", "guest.json"],
    );
    let guest = guest.finish(true);
    let host = host.finish(true);
    assert_eq!(host["replay"], guest["replay"]);
    assert_eq!(host["replay"]["state"]["supplies"]["felled_by"], 2);
    assert_eq!(p.take("guest.json").inputs()[7][0], Action::Wait);
    assert_eq!(p.take("host.json").inputs()[7][1], Action::Fell);
}

#[test]
fn rejects_invalid_flags_orders_existing_saves_and_wrong_plan_join() {
    let p = Project::new();
    fs::write(p.0.join("existing.json"), b"keep").unwrap();
    for (file, contents) in [
        ("empty.json", "[]"),
        ("array.json", r#"[[7,"wait"]]"#),
        (
            "duplicate.json",
            r#"[{"tick":7,"action":"wait"},{"tick":7,"action":"fell"}]"#,
        ),
        ("field.json", r#"[{"tick":7,"tick":8,"action":"wait"}]"#),
        ("version.json", r#"[{"tick":7,"action":"tend"}]"#),
        ("haul.json", r#"[{"tick":7,"action":"haul"}]"#),
        ("outside.json", r#"[{"tick":8,"action":"wait"}]"#),
    ] {
        fs::write(p.0.join(file), contents).unwrap();
        p.spawn(
            "plan.json",
            &[
                "serve", "player", "0", "2", "--start", "7", "--stop", "8", "--orders", file,
            ],
        )
        .finish(false);
    }
    for args in [
        &["serve", "player", "0", "2", "--save", "existing.json"][..],
        &["join", "9", "2", "--save", "existing.json"],
        &["serve", "player", "0", "2", "--save", "wrong.cmd"],
        &["serve", "player", "0", "1"],
        &["serve", "player", "0", "2,2"],
        &["serve", "dedicated", "0", "2", "--orders", "outside.json"],
        &["serve", "dedicated", "0", "2", "--rate", "31"],
        &["serve", "player", "0", "2", "--resume", "--start", "0"],
        &["join", "9", "2", "--stop", "9"],
        &["join", "9", "2", "--rate", "1"],
    ] {
        p.spawn("plan.json", args).finish(false);
    }
    assert_eq!(fs::read(p.0.join("existing.json")).unwrap(), b"keep");

    let mut other: Value = serde_json::from_str(SAMPLE).unwrap();
    other["world"] = json!(43);
    p.file("other.json", &other);
    let host = p.spawn(
        "plan.json",
        &["serve", "player", "0", "2", "--start", "7", "--stop", "8"],
    );
    let port = host.listening();
    p.spawn(
        "other.json",
        &[
            "join",
            &port,
            "2",
            "--start",
            "7",
            "--save",
            "rejected.json",
        ],
    )
    .finish(false);
    assert!(!p.0.join("rejected.json").exists());
}

#[test]
fn host_saves_the_accepted_prefix_when_a_joined_guest_exits() {
    let p = Project::new();
    p.file("later.json", &json!([{"tick":8,"action":"wait"}]));
    let mut host = p.spawn(
        "plan.json",
        &[
            "serve",
            "player",
            "0",
            "2",
            "--start",
            "7",
            "--stop",
            "8",
            "--save",
            "partial.json",
        ],
    );
    let port = host.listening();
    let mut guest = p.spawn(
        "plan.json",
        &[
            "join",
            &port,
            "2",
            "--start",
            "7",
            "--orders",
            "later.json",
            "--save",
            "guest.json",
        ],
    );
    // Turn 8 is within the plan, but outside the host's negotiated one-turn run.
    guest.finish(false);
    host.finish(false);
    assert!(!p.0.join("guest.json").exists());
    let partial = p.take("partial.json");
    assert_eq!(partial.ticks(), 7);
}

#[test]
fn an_interrupted_carrier_can_deliver_on_a_different_host() {
    let p = Project::new();
    let mission = Mission::read(CEDAR.as_bytes()).unwrap();
    let mut live = Live::new(&mission).unwrap();
    live.guide_to(58).unwrap();
    p.file("trail.json", &live.capture().unwrap());
    p.file(
        "deliver.json",
        &json!([
            {"tick":78,"action":"wait"},
            {"tick":79,"action":"haul"}
        ]),
    );
    live.guide_to(78).unwrap();
    for action in [Action::Wait, Action::Haul] {
        live.control([None, None, Some(action), None]).unwrap();
    }
    live.guide_to(87).unwrap();
    let reference = serde_json::to_vec(&live.capture().unwrap()).unwrap();
    for role in ["player", "dedicated"] {
        let host_file = format!("{role}-host.json");
        let guest_file = format!("{role}-guest.json");
        let mut host = p.spawn(
            "trail.json",
            &[
                "serve", role, "0", "3", "--resume", "--stop", "87", "--save", &host_file,
            ],
        );
        let port = host.listening();
        let mut worker = p.spawn(
            "trail.json",
            &[
                "join",
                &port,
                "3",
                "--resume",
                "--orders",
                "deliver.json",
                "--save",
                &guest_file,
            ],
        );
        let guest = worker.finish(true);
        let server = host.finish(true);
        assert_eq!(server["replay"], guest["replay"]);
        assert_eq!(guest["replay"]["state"]["supplies"]["timber"], 2);
        assert_eq!(
            guest["replay"]["state"]["hauling"]["carried"],
            json!([0, 0, 0, 0])
        );
        for file in [host_file, guest_file] {
            assert_eq!(fs::read(p.0.join(file)).unwrap(), reference);
        }
    }
}
