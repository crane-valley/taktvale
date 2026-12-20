//! Exchange the same files across two native runners without a shared runtime.
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::File,
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
};
use taktvale_action::{Action, Arena, Command as Input, Id, SAVE_BYTES, Side};

fn exchange(name: &str, local: &[u8]) -> Vec<u8> {
    if let Some(root) = env::var_os("TAKTVALE_SAVE_EXPORT") {
        File::create_new(PathBuf::from(root).join(name))
            .unwrap()
            .write_all(local)
            .unwrap();
    }
    if let Some(root) = env::var_os("TAKTVALE_SAVE_IMPORT") {
        let mut foreign = Vec::new();
        File::open(PathBuf::from(root).join(name))
            .unwrap()
            .take(local.len() as u64 + 1)
            .read_to_end(&mut foreign)
            .unwrap();
        assert!(foreign == local, "platform mismatch in {name}");
        return foreign;
    }
    local.to_vec()
}

#[test]
fn resume_all_arena_boundaries() {
    let mut a = Arena::default();
    a.spawn(0, Side::Player, 3, 3, 255).unwrap();
    a.spawn(1, Side::Player, 5, 3, 255).unwrap();
    a.spawn_with_windup(2, Side::Enemy, 4, 3, 255, 8).unwrap();
    a.spawn(3, Side::Enemy, 12, 3, 255).unwrap();
    let mut inputs = Vec::new();
    let mut frames = Vec::new();
    let mut saves = a.save().to_vec();
    for tick in 0..64 {
        let batch: Vec<_> = a
            .ready_players()
            .map(|actor| {
                let action = match (actor, tick % 8) {
                    (Id(0, _), 0) => Action::Dodge,
                    (Id(1, _), 0) => Action::Right,
                    (Id(1, _), 1) => Action::Left,
                    _ => Action::Attack,
                };
                Input { actor, action }
            })
            .collect();
        frames.push(a.step(&batch).unwrap());
        inputs.push(batch);
        saves.extend(a.save());
    }
    let data = exchange("arena.bin", &saves);
    let trace = exchange("frames.json", &serde_json::to_vec(&frames).unwrap());
    for (cut, snapshot) in data.as_chunks::<SAVE_BYTES>().0.iter().enumerate() {
        let mut restored = Arena::load(snapshot).unwrap();
        assert_eq!(restored.save(), *snapshot);
        let mut replay = frames[..cut].to_vec();
        for batch in &inputs[cut..] {
            replay.push(restored.step(batch).unwrap());
        }
        assert_eq!(restored, a);
        assert_eq!(replay, frames);
        assert!(serde_json::to_vec(&replay).unwrap() == trace, "cut {cut}");
    }
    assert_eq!(
        format!("{:x}", Sha256::digest(&saves)),
        "c5347bfdd2a6ef222f6d80e2676a29d372992db3accb1826f341ab272d521b44"
    );
}

fn cli(args: &[&str], input: &[u8], exit: i32) -> Vec<u8> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_taktvale"))
        .arg("--read-only")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    out.stdout
}

#[test]
fn resume_exported_scenarios() {
    let mut tuned: serde_json::Value =
        serde_json::from_slice(include_bytes!("../examples/crossfire.json")).unwrap();
    tuned["content"] = serde_json::json!({"version":2,"enemy":[2,1],"windup":8});
    tuned["ticks"] = serde_json::json!(12);
    for (name, case, ticks, exit) in [
        (
            "sample",
            include_bytes!("../examples/crossfire.json").to_vec(),
            6,
            0,
        ),
        ("tuned", serde_json::to_vec(&tuned).unwrap(), 12, 3),
    ] {
        let full = cli(&["run"], &case, exit);
        if name == "sample" {
            assert_eq!(full, include_bytes!("crossfire.trace.json"));
        }
        let expected = exchange(&format!("{name}-trace.json"), &full);
        for cut in 0..=ticks {
            let local = cli(&["checkpoint", &cut.to_string()], &case, 0);
            match (name, cut) {
                ("sample", 2) => assert_eq!(local, include_bytes!("crossfire.checkpoint.json")),
                ("tuned", 4) => assert_eq!(local, include_bytes!("tuned.checkpoint.json")),
                _ => (),
            }
            let save = exchange(&format!("{name}-{cut}.json"), &local);
            let resumed = cli(&["resume"], &save, exit);
            assert!(resumed == expected, "{name} cut {cut}");
        }
    }
}

#[test]
fn invalid_checkpoint_requests_return_no_partial_trace() {
    for (args, input, code) in [
        (
            vec!["checkpoint", "7", "--sample"],
            Vec::new(),
            "invalid_tick",
        ),
        (
            vec!["checkpoint", "-1", "--sample"],
            Vec::new(),
            "invalid_tick",
        ),
        (vec!["resume"], vec![b' '; 65_537], "input_limit"),
        (vec!["resume"], b"{}".to_vec(), "invalid_checkpoint"),
        (
            vec!["resume"],
            include_bytes!("crossfire.trace.json").to_vec(),
            "invalid_checkpoint",
        ),
    ] {
        let v: serde_json::Value = serde_json::from_slice(&cli(&args, &input, 2)).unwrap();
        assert_eq!(v["error"]["code"], code);
        assert!(v.get("frames").is_none());
    }
}
