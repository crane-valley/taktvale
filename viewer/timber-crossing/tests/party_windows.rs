#![cfg(all(windows, target_arch = "x86_64"))]

use serde_json::Value;
use std::{
    env, fs,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant, SystemTime},
};
use taktvale_action::crossing::{Action, HEARTH, Live, Mission, Take};

const TIMEOUT: Duration = Duration::from_secs(60);

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Process {
    child: Child,
    lines: Receiver<io::Result<String>>,
    reader: Option<thread::JoinHandle<()>>,
}

impl Process {
    fn spawn(dir: &Path, args: &[&str]) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_taktvale-crossing"));
        cmd.current_dir(dir)
            .args(args)
            .args(["--smoke", "--debug"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if env::var("TAKTVALE_CROSSING_WARP").ok().as_deref() == Some("1") {
            cmd.arg("--warp");
        }
        let mut child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("Spawn {args:?}: {e}"));
        let stdout = child.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            lines,
            reader: Some(reader),
        }
    }

    fn row(&self) -> Value {
        let line = self
            .lines
            .recv_timeout(TIMEOUT)
            .expect("Expected child JSON before timeout")
            .expect("Read child stdout");
        let value: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"));
        assert_eq!(value["version"], 1, "{value}");
        value
    }

    fn finish(&mut self) -> Value {
        let report = self.row();
        let end = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "{status}: {report}");
                return report;
            }
            assert!(Instant::now() < end, "Child did not exit: {report}");
            thread::sleep(Duration::from_millis(10));
        }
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

fn pair(dir: &Path, first: bool, oracle: &Live<'_>) {
    let (start, end, stop) = if first {
        (94, 104, "104")
    } else {
        (104, 134, "134")
    };
    let source = if first {
        ["--hearth", "--start", "94"]
    } else {
        ["--take", "host.json", "--resume"]
    };
    let [host_file, guest_file] = if first {
        ["host.json", "guest.json"]
    } else {
        ["continued-host.json", "continued-guest.json"]
    };
    let mut args_host = vec![
        "host", "0", "4", "--stop", stop, "--guide", "--save", host_file,
    ];
    args_host.extend(source);
    let mut host = Process::spawn(dir, &args_host);
    let event = host.row();
    assert_eq!(event["event"], "listening", "{event}");
    let port = event["port"].as_u64().expect("Listening port");
    assert!((1..=u64::from(u16::MAX)).contains(&port));
    let port = port.to_string();
    let mut args_guest = vec!["join", &port, "4", "--samples", "4", "--save", guest_file];
    args_guest.extend(source);
    if !first {
        args_guest.push("--guide");
    }
    let mut guest = Process::spawn(dir, &args_guest);
    let replay = oracle.summary().unwrap();
    for (report, role, seat, samples) in [
        (host.finish(), "player", 1, 1),
        (guest.finish(), "guest", 4, 4),
    ] {
        assert_eq!(report["session"]["tick"], end);
        assert_eq!(report["party"]["role"], role);
        assert_eq!(report["party"]["seat"], seat);
        assert_eq!(report["party"]["start"], start);
        assert_eq!(report["party"]["end"], end);
        assert_eq!(report["party"]["traffic"]["receipts"], end - start);
        for key in ["trace_sha256", "input_sha256"] {
            assert_eq!(report["session"]["replay"][key], replay[key]);
        }
        assert!(report["display"]["frames"].as_u64().is_some_and(|n| n > 0));
        assert_eq!(report["graphics"]["device"]["stage_samples"], samples);
        assert_eq!(report["graphics"]["warnings"], 0);
    }

    let host = fs::read(dir.join(host_file)).unwrap();
    let guest = fs::read(dir.join(guest_file)).unwrap();
    assert_eq!(host, guest, "Host and guest take bytes differ");
    let take = Take::read(&host).unwrap();
    assert_eq!(take.ticks(), end as u32);
    assert_eq!(take.inputs()[98][3], Action::Wait);
    assert_eq!(take.resume().unwrap().summary().unwrap(), replay);
    assert_eq!(
        serde_json::from_slice::<Value>(&host).unwrap(),
        oracle.capture().unwrap()
    );
}

#[test]
#[ignore = "requires a Windows desktop session and D3D12 debug tools"]
fn native_party_records_guest_override_and_resumes_same_take() {
    let id = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let root = env::temp_dir().join(format!("crossing-native-{}-{id}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    let mission = Mission::read(HEARTH.as_bytes()).unwrap();
    let mut oracle = Live::new(&mission).unwrap();
    oracle.guide_to(94).unwrap();
    while oracle.tick() < 104 {
        oracle
            .control([None, None, None, Some(Action::Wait)])
            .unwrap();
    }
    pair(&project.0, true, &oracle);
    oracle.guide_to(134).unwrap();
    pair(&project.0, false, &oracle);
}
