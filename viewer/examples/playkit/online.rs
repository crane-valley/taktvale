//! Build a neutral play kit. All invitations stay outside the archive.
use super::*;
mod race;
pub(super) mod server;
use std::{
    io::{BufRead, BufReader},
    process::Child,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const ENTRY: &str = "taktvale-online";
const START: &str = "@echo off\r\nsetlocal\r\npushd \"%~dp0\" || exit /b 1\r\n.\\taktvale-online.exe lobby\r\nset RESULT=%ERRORLEVEL%\r\npopd\r\npause\r\nexit /b %RESULT%\r\n";

fn capabilities(dir: &Path) -> Result<Value> {
    let report: Value = serde_json::from_slice(&run(payload::client(dir, ENTRY).arg("info"))?)?;
    ensure!(
        report["event"] == "capabilities"
            && report["wire"] == 1
            && report["room_versions"] == json!([1, 2])
            && report["observations"] == "TVR1"
            && report["games"] == json!(["emberford", "alder", "race"])
            && report["routes"] == json!(["direct", "relay"])
            && report["source"].as_str().is_some_and(|s| s.len() == 64),
        "Unexpected room capabilities"
    );
    Ok(report)
}

fn check(dir: &Path) -> Result<Value> {
    let report = capabilities(dir)?;
    let alder: Value = serde_json::from_slice(&run(payload::client(dir, "taktvale-alder")
        .args(["inspect", "0"])
        .env_remove("TAKTVALE_DXC"))?)?;
    ensure!(
        alder["cursor"] == 0 && alder["world"]["state"].is_string(),
        "Unexpected play kit capabilities"
    );
    if cfg!(windows) {
        ensure!(
            fs::read(dir.join("Start.cmd"))? == START.as_bytes(),
            "Unexpected room launcher"
        );
    }
    Ok(
        json!({"capabilities":report,"initial":alder["world"]["state"],
        "scene":hash(&dir.join("trail.json"))?}),
    )
}

pub(super) fn install(root: &Path, dir: &Path) -> Result<Value> {
    data::copy(
        root.join("viewer/bellback/examples/trail.json"),
        dir.join("trail.json"),
    )?;
    if cfg!(windows) {
        fs::write(dir.join("Start.cmd"), START)?;
    }
    fs::write(dir.join("START-HERE.md"), include_str!("ONLINE.md"))?;
    check(dir)
}

// Always reap the host and both guests before removing temporary identities.
struct Peer {
    child: Child,
    events: Receiver<String>,
}
impl Peer {
    fn launch(cmd: &mut Command) -> Result<Self> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .env_remove("TAKTVALE_DXC")
            .spawn()?;
        let output = child.stdout.take().context("No room transcript")?;
        let (tx, events) = mpsc::channel();
        thread::spawn(move || {
            for row in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(row).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, events })
    }

    fn read(&self, event: &str) -> Result<Value> {
        let line = self.events.recv_timeout(Duration::from_secs(30))?;
        let info: Value = serde_json::from_str(&line)?;
        ensure!(info["event"] == event, "Expected a room {event} event");
        Ok(info)
    }

    fn finish(&mut self) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = self.child.try_wait()? {
                ensure!(status.success(), "Room command failed");
                return Ok(());
            }
            ensure!(Instant::now() < until, "Room command did not finish");
            thread::sleep(Duration::from_millis(20));
        }
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn exercise_room(dir: &Path, out: &Path, private: &Path) -> Result<()> {
    let keys = private.join("room");
    run(payload::client(dir, ENTRY)
        .args(["provision", "emberford", "2"])
        .arg(&keys))?;
    let mut host = Peer::launch(
        payload::client(dir, ENTRY)
            .arg("host")
            .arg(keys.join("host"))
            .arg(out.join("expedition"))
            .args(["--listen", "127.0.0.1:0", "--until", "24"]),
    )?;
    let ready = host.read("hosting")?;
    let endpoint = ready["endpoint"]
        .as_str()
        .context("Missing room endpoint")?;
    let mut peers = Vec::new();
    for n in [1, 2] {
        let path = out.join(format!("recording-{n}.json"));
        let player = Peer::launch(
            payload::client(dir, ENTRY)
                .arg("play")
                .arg(keys.join(format!("player-{n}")))
                .args(["--direct", endpoint])
                .arg(&path)
                .args(["--guide", "--until", "24"]),
        )?;
        peers.push((player, path));
    }
    let stopped = host.read("stopped")?;
    host.finish()?;
    ensure!(
        stopped["drained"] == true
            && stopped["transport_errors"] == 0
            && stopped["cursor"] == 24
            && stopped["traffic"]["joined"] == 2
            && stopped["traffic"]["lost"] == 0,
        "Expected two uninterrupted expedition players"
    );
    for (i, (peer, _)) in peers.iter_mut().enumerate() {
        peer.finish()?;
        ensure!(
            peer.read("waiting")?["seat"] == i + 1,
            "Unexpected waiting player"
        );
        let row = peer.events.recv_timeout(Duration::from_secs(5))?;
        let record: Value = serde_json::from_str(&row)?;
        ensure!(
            record["end"]["boundary"] == 24
                && record["players"] == 3
                && record["joined"] == 0
                && record["seat"] == i
                && record["end"]["state"] == stopped["state"],
            "Expedition host and guest disagree"
        );
        ensure!(
            peer.read("closed")?["seat"] == i + 1,
            "Unexpected departing player"
        );
    }
    ensure!(
        fs::read(&peers[0].1)? == fs::read(&peers[1].1)?,
        "Room recordings differ"
    );
    Ok(())
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let meta: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    ensure!(meta["online"] == check(dir)?, "Inconsistent online kit");
    let world = out.join("alder");
    run(payload::client(dir, "taktvale-camp")
        .arg("create")
        .arg(&world)
        .arg("--sample"))?;
    let village: Value = serde_json::from_slice(&run(payload::client(dir, "taktvale-camp")
        .arg("inspect")
        .arg(world))?)?;
    ensure!(
        village["world"]["state"] == meta["online"]["initial"],
        "Initial village differs"
    );
    with_private(out, |private| {
        exercise_room(dir, out, private)?;
        race::exercise(dir, out, private)
    })
}

fn with_private(out: &Path, run: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let private = out.join("invitations");
    fs::create_dir(&private)?;
    let checked = run(&private);
    fs::remove_dir_all(&private)?;
    checked
}
