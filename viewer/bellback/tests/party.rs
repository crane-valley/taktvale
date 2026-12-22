//! Exercise the installed command boundary against an independent expedition host.
use serde_json::Value;
use std::{
    env, fs,
    io::Read,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime},
};
use taktvale_action::frontier::{
    Button, Save,
    crew::{Host, Log},
};

const EXE: &str = env!("CARGO_BIN_EXE_taktvale-bellback");
struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("entry.json"));
        let _ = fs::remove_file(self.0.join("joined.json"));
        let _ = fs::remove_dir(&self.0);
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn client(smoke: bool) {
    let id = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = env::temp_dir().join(format!("bellback party {}-{id}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let dir = Sandbox(path);
    let entry = dir.0.join("entry.json");
    let seed = Command::new(EXE).arg("entry").arg(&entry).output().unwrap();
    assert!(seed.status.success());
    let data = fs::read(&entry).unwrap();
    let prefix = Save::read(&data).unwrap();
    assert_eq!(prefix.tick, 901);
    let occupied = Command::new(EXE).arg("entry").arg(&entry).output().unwrap();
    assert!(!occupied.status.success());
    assert_eq!(fs::read(&entry).unwrap(), data);
    let mut server = Host::bind(Log::restore(&prefix).unwrap(), 0, 2, true).unwrap();
    for _ in 0..11 {
        server.advance(None).unwrap();
    }
    let flag = if smoke { "--smoke" } else { "--guide" };
    let port = server.port().unwrap().to_string();
    let mut child = Process(
        Command::new(EXE)
            .current_dir(&dir.0)
            .args([
                "--save",
                "entry.json",
                "join",
                &port,
                "1",
                "joined.json",
                flag,
                "--until",
                "948",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut out = child.0.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut data = Vec::new();
        out.read_to_end(&mut data).unwrap();
        data
    });
    server.wait(Duration::from_secs(20)).unwrap();
    for tick in 912..948 {
        let turn = server.advance(None).unwrap();
        assert_eq!(turn.players, 3);
        if smoke && tick == 912 {
            assert_eq!(turn.commands[1].button, Button::Dodge);
        }
        if smoke {
            thread::sleep(Duration::from_millis(12));
        }
    }
    let limit = Instant::now() + Duration::from_secs(12);
    let result = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < limit, "Party client did not exit");
        thread::sleep(Duration::from_millis(10));
    };
    assert!(result.success());
    let report: Value = serde_json::from_slice(&reader.join().unwrap()).unwrap();
    assert_eq!(report["traffic"]["catchup"], 11);
    assert_eq!(report["joined"], 912);
    assert_eq!(report["submitted"], u32::from(smoke));
    assert_eq!(report["stop"], "limit");
    assert_eq!(report["end"]["trace"], server.log().save().trace);
    if smoke {
        assert_eq!(report["display"]["last_applied"], 948);
        assert_eq!(report["display"]["renderer"]["warnings"], 0);
        assert!((1..=6).contains(&report["display"]["frames"].as_u64().unwrap()));
    }
    assert_eq!(
        fs::read(dir.0.join("joined.json")).unwrap(),
        serde_json::to_vec(&server.log().save()).unwrap()
    );
}
#[test]
fn join_a_running_session_and_publish_the_same_prefix() {
    client(false);
}
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "requires a Windows desktop session and the D3D12 debug layer"]
fn window_catches_up_before_its_first_input() {
    client(true);
}
