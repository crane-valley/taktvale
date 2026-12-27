use serde_json::Value;
use std::{fs, path::PathBuf, process::Command, thread, time::Duration};
use taktvale_action::{
    hunt::{Button, Command as Input, SAMPLE, Script},
    party::{Client, Host, Timeline},
};

fn short() -> Timeline {
    let mut script = Script::read(SAMPLE.as_bytes()).unwrap();
    script.ticks = 128;
    script.offline.clear();
    Timeline::new(script).unwrap()
}

#[test]
fn unexpected_loss_then_new_client_replays_before_resuming() {
    let mut h = Host::bind(short(), 0, 2, false).unwrap();
    let port = h.port().unwrap();
    let first = thread::spawn(move || {
        let mut c = Client::connect(short(), port, 1).unwrap();
        for _ in 0..12 {
            c.advance(None).unwrap();
        }
        c.timeline().digest()
    });
    h.wait_for_players(Duration::from_secs(5)).unwrap();
    for _ in 0..12 {
        h.advance(None).unwrap();
    }
    assert_eq!(first.join().unwrap(), h.timeline().digest());
    h.advance(None).unwrap();
    assert_eq!(h.timeline().last().departed, [1]);
    assert_eq!(h.connected(), 0);
    for _ in 0..7 {
        h.advance(None).unwrap();
    }
    let second = thread::spawn(move || {
        let mut c = Client::connect(short(), port, 1).unwrap();
        assert_eq!(c.binding(), 2);
        assert_eq!(c.traffic().catchup_ticks, 20);
        let input = Input {
            x: 1,
            z: 0,
            button: Button::Jump,
        };
        c.advance(Some(input)).unwrap();
        assert_eq!(c.timeline().orders(20).unwrap().commands[1], input);
        assert_eq!(c.timeline().last().joined, [1]);
        while !c.timeline().complete() {
            c.advance(None).unwrap();
        }
        c.timeline().digest()
    });
    h.wait_for_players(Duration::from_secs(5)).unwrap();
    while !h.timeline().complete() {
        h.advance(None).unwrap();
    }
    assert_eq!(h.timeline().digest(), second.join().unwrap());
    assert_eq!(h.traffic().receipts, 1);
    assert_eq!(h.timeline().hunt().state().members[1].generation, 2);
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Each host owns a different output directory and an ephemeral listener.
fn compare_hosts(seats: u32, run: impl Fn(&str, u32) -> Vec<u8> + Sync) {
    thread::scope(|scope| {
        let player = scope.spawn(|| run("player", seats - 1));
        let dedicated = run("dedicated", seats);
        assert_eq!(player.join().unwrap(), dedicated);
    });
}

#[test]
fn independent_processes_confirm_the_same_record_after_rejoining() {
    let dir = std::env::temp_dir().join(format!("taktvale-party-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = Temp(dir);
    let mut script = Script::read(SAMPLE.as_bytes()).unwrap();
    script.ticks = 720;
    script.boss.health = 300;
    let file = root.0.join("scene.json");
    fs::write(&file, serde_json::to_vec(&script).unwrap()).unwrap();
    compare_hosts(4, |mode, receipts| {
        let path = root.0.join(mode);
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .args(["lab", mode, "4"])
            .arg(&path)
            .arg("--scene")
            .arg(&file)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(
            report["build"],
            serde_json::json!({"source":env!("ACTION_SOURCE"),"rustc":env!("ACTION_RUSTC"),"target":env!("ACTION_TARGET"),"profile":env!("ACTION_PROFILE")})
        );
        assert_eq!(report["traffic"]["receipts"], receipts);
        assert_eq!(report["traffic"]["catchup_ticks"], 124);
        assert_eq!(report["traffic"]["lost"], 1);
        assert_eq!(report["summary"]["rejoins"], 1);
        assert_eq!(report["summary"]["awards"], serde_json::json!([1, 1, 1, 1]));
        let record = path.join("session.tvh");
        let restored = Timeline::load(&record).unwrap();
        assert!(restored.save(&record).is_err());
        assert_eq!(restored.digest(), report["trace"]);
        fs::read(record).unwrap()
    });
}

#[test]
fn two_stalled_peers_do_not_cost_the_healthy_guest_its_turn() {
    let mut h = Host::bind(short(), 0, 0b0111, false).unwrap();
    let port = h.port().unwrap();
    let stalled = |slot| {
        thread::spawn(move || {
            let mut c = Client::connect(short(), port, slot).unwrap();
            c.advance(None).unwrap();
            c
        })
    };
    let a = stalled(0);
    let b = stalled(1);
    let guest = thread::spawn(move || {
        let mut c = Client::connect(short(), port, 2).unwrap();
        c.advance(None).unwrap();
        c.advance(Some(Input {
            x: 1,
            z: -1,
            button: Button::Jump,
        }))
        .unwrap();
        c.timeline().digest()
    });
    h.wait_for_players(Duration::from_secs(5)).unwrap();
    h.advance(None).unwrap();
    let _stalled = (a.join().unwrap(), b.join().unwrap());
    let start = std::time::Instant::now();
    h.advance(None).unwrap();
    assert!(start.elapsed() < Duration::from_secs(8));
    assert_eq!(h.connected(), 4);
    assert_eq!(h.traffic().lost, 2);
    assert_eq!(h.timeline().last().departed, [0, 1]);
    assert_eq!(
        h.timeline().orders(1).unwrap().commands[2].button,
        Button::Jump
    );
    assert_eq!(h.timeline().digest(), guest.join().unwrap());
}

fn check_invalid_gaps(binary: &str, root: &Temp) {
    for gap in [["0", "2", "5"], ["1", "3", "3"], ["1", "963", "3800"]] {
        let path = root.0.join("invalid");
        let result = Command::new(binary)
            .args(["frontier", "lab", "player", "2"])
            .arg(&path)
            .arg("--gap")
            .args(gap)
            .output()
            .unwrap();
        assert!(!result.status.success() && !path.exists());
    }
}

#[test]
fn expedition_rejoins_mid_battle_and_receipts_match_every_report() {
    use taktvale_action::frontier::Save;
    let dir = std::env::temp_dir().join(format!("taktvale-crew-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = Temp(dir);
    let binary = env!("CARGO_BIN_EXE_taktvale-party");
    compare_hosts(2, |mode, friends| {
        let path = root.0.join(mode);
        let run = Command::new(binary)
            .args(["frontier", "lab", mode, "2"])
            .arg(&path)
            .args(["--gap", "1", "465", "1263"])
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        let report: Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(report["traffic"]["receipts"], friends);
        assert_eq!(report["traffic"]["catchup"], 798);
        assert_eq!(
            report["traffic"]["fallback"],
            serde_json::json!([0, 798, 0, 0])
        );
        assert_eq!(report["offline_match"], true);
        assert_eq!(report["run"]["stage"], "won");
        assert_eq!(report["run"]["rewards"], serde_json::json!([1, 1, 1, 1]));
        let record = fs::read(path.join("save.json")).unwrap();
        thread::scope(|scope| {
            // Only start the negative player cases once that host has closed
            // its guests. They can overlap the independent replay of its save.
            if mode == "player" {
                scope.spawn(|| check_invalid_gaps(binary, &root));
            }
            let save = Save::read(&record).unwrap();
            assert_eq!(save.verify().unwrap().game().report(), report["run"]);
            assert_eq!(
                Save::read(&fs::read(path.join("left.json")).unwrap())
                    .unwrap()
                    .tick,
                465
            );
        });
        record
    });
}
