use super::*;
use std::io::{BufRead, BufReader};
use taktvale_action::frontier::campaign::{Manifest, sample};

struct Camp(PathBuf);
impl Drop for Camp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Camp {
    fn new(label: &str) -> Self {
        let id = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("road party {label} {}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let camp = Self(dir);
        let project = camp.0.join("Book");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("campaign.json"), sample::MANIFEST).unwrap();
        let manifest = Manifest::read(sample::MANIFEST).unwrap();
        for (name, mission) in manifest.files().zip(sample::templates().unwrap()) {
            fs::write(project.join(name), serde_json::to_vec(&mission).unwrap()).unwrap();
        }
        camp
    }
    fn player(&self, op: &str) -> Command {
        let mut cmd = Command::new(EXE);
        cmd.current_dir(&self.0)
            .args(["road", op, "Book"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        cmd
    }
    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.join(file)).unwrap()
    }
}

fn finish(mut proc: Process) -> Value {
    let mut stdout = proc.0.stdout.take().unwrap();
    let reply = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).unwrap();
        bytes
    });
    let end = Instant::now() + Duration::from_secs(45);
    loop {
        if let Some(status) = proc.0.try_wait().unwrap() {
            assert!(status.success(), "{status}");
            break;
        }
        assert!(Instant::now() < end, "A participant did not finish");
        thread::sleep(Duration::from_millis(10));
    }
    serde_json::from_slice(&reply.join().unwrap()).unwrap()
}

fn pair(
    camp: &Camp,
    start: &[&str],
    next: &[&str],
    host_dir: &str,
    guest_dir: &str,
    limit: &[&str],
) -> [Value; 2] {
    let mut host = Process(
        camp.player("host")
            .args(["spark", "0", "2", host_dir])
            .args(start)
            .arg("--guide")
            .args(limit)
            .arg("--fast")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut events = BufReader::new(host.0.stderr.take().unwrap());
    let mut line = String::new();
    events.read_line(&mut line).unwrap();
    let hello: Value = serde_json::from_str(&line)
        .unwrap_or_else(|_| panic!("Host failed before opening: {line}"));
    assert_eq!(hello["event"], "listening");
    let port = hello["port"].as_u64().unwrap().to_string();
    let guest = Process(
        camp.player("join")
            .args(["spark", &port, "1", guest_dir])
            .args(next)
            .arg("--guide")
            .args(limit)
            .spawn()
            .unwrap(),
    );
    let owner = thread::spawn(move || finish(host));
    let remote = finish(guest);
    let local = owner.join().unwrap();
    assert_eq!(local["head"], remote["head"]);
    assert_eq!(
        local["party"]["save_sha256"],
        remote["party"]["save_sha256"]
    );
    for name in ["party.json", "progress.json", "resume.json"] {
        assert_eq!(
            camp.read(&format!("{host_dir}/{name}")),
            camp.read(&format!("{guest_dir}/{name}"))
        );
    }
    [local, remote]
}

#[test]
fn a_late_seat_can_resume_a_host_and_seal_the_exact_same_camp() {
    let camp = Camp::new("fork");
    let [first, _] = pair(&camp, &[], &[], "lead", "other", &["--until", "47"]);
    assert_eq!(first["board"]["held_at"], 47);
    assert_eq!(first["deliveries"].as_array().unwrap().len(), 0);
    assert_eq!(camp.read("lead/party.json"), camp.read("other/active.json"));
    let [a, b] = pair(
        &camp,
        &["--resume", "lead"],
        &[],
        "second lead",
        "late",
        &[],
    );
    assert_eq!(a["party"]["prefix"], 47);
    assert_eq!(b["party"]["prefix"], 0);
    assert_eq!(b["party"]["traffic"]["catchup"], 47);
    assert_eq!(a["deliveries"].as_array().unwrap().len(), 1);
    assert_eq!(a["board"]["selected"], "ford");
    assert!(b["board"]["held_at"].is_null());
    let direct = finish(Process(
        camp.player("practice")
            .args(["spark", "local"])
            .spawn()
            .unwrap(),
    ));
    assert_eq!(a["head"], direct["head"]);
    assert_eq!(
        camp.read("late/progress.json"),
        camp.read("local/progress.json")
    );
    assert_eq!(
        camp.read("second lead/attempt-01-spark/start.json"),
        camp.read("lead/active.json")
    );
}

#[test]
fn invalid_network_arguments_do_not_open_a_lobby_or_reserve_a_directory() {
    let camp = Camp::new("reject");
    for args in [
        &["quarry", "0", "2", "bad", "--guide"][..],
        &["spark", "0", "5", "bad", "--guide"],
        &["spark", "0", "2", "bad", "--until", "0"],
        &["spark", "0", "2", "bad", "--guide", "--select", "quarry"],
    ] {
        let out = camp.player("host").args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(!camp.0.join("bad").exists());
    }
}

#[test]
fn four_socket_peers_split_an_order_once_and_return_to_the_same_camp() {
    let camp = Camp::new("order");
    let plan = include_str!("../../examples/scout.json");
    fs::write(camp.0.join("scout.json"), plan).unwrap();
    let run = |out: &str, args: &[&str]| {
        let reply = finish(Process(
            camp.player("drill")
                .args(["spark", out])
                .args(args)
                .spawn()
                .unwrap(),
        ));
        let party = &reply["party"];
        assert_eq!(party["guests"].as_array().unwrap().len(), 3);
        assert_eq!(
            party["traffic"]["fallback"],
            serde_json::json!([0, 0, 0, 0])
        );
        for i in 1usize..=3 {
            let member = &party["guests"][i - 1];
            assert_eq!(member["seat"], i);
            assert_eq!(member["save_sha256"], party["save_sha256"]);
            assert_eq!(
                camp.read(&format!("{out}/seat-{i}.json")),
                camp.read(&format!("{out}/party.json"))
            );
        }
        reply
    };
    let at = run("outbound", &["--orders", "scout.json", "--until", "9"]);
    assert_eq!(at["board"]["held_at"], 9);
    assert_eq!(at["party"]["guests"][1]["submitted"], 9);
    let done = run("home", &["--resume", "outbound", "--orders", "scout.json"]);
    assert_eq!(done["party"]["guests"][1]["submitted"], 6);
    assert_eq!(done["party"]["traffic"]["receipts"], 3);
    let direct = run("straight", &["--orders", "scout.json"]);
    assert_eq!(direct["party"]["guests"][1]["submitted"], 15);
    assert_eq!(direct["head"], done["head"]);
    assert_eq!(done["deliveries"].as_array().unwrap().len(), 1);
    assert_eq!(
        camp.read("home/progress.json"),
        camp.read("straight/progress.json")
    );
    let baseline = finish(Process(
        camp.player("practice")
            .args(["spark", "solo"])
            .spawn()
            .unwrap(),
    ));
    assert_ne!(direct["head"], baseline["head"]);

    for args in [
        &["--orders", "scout.json", "--orders", "scout.json"][..],
        &["--resume", "outbound", "--until", "9"],
        &["--guide"],
        &["--until", "999999"],
    ] {
        let r = camp
            .player("drill")
            .args(["spark", "bad"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(2));
        assert!(!camp.0.join("bad").exists());
    }
}
