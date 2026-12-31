use super::*;
mod race;
pub(super) mod server;
use std::{
    io::{BufRead, BufReader, Write},
    process::Child,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use taktvale_host::{
    journal::hex,
    session::{PROTOCOL, identity},
};
use taktvale_settlement::Camp;

const ENTRY: &str = "taktvale-online";
const START: &str = "@echo off\r\nsetlocal\r\npushd \"%~dp0\" || exit /b 1\r\n.\\taktvale-online.exe lobby\r\nset RESULT=%ERRORLEVEL%\r\npopd\r\npause\r\nexit /b %RESULT%\r\n";

fn capabilities(dir: &Path) -> Result<Value> {
    let report: Value = serde_json::from_slice(&run(client(dir, ENTRY).arg("info"))?)?;
    ensure!(
        report["event"] == "capabilities"
            && report["protocol"] == PROTOCOL
            && report["sessions"]["alder"] == hex(&identity::<Camp>())
            && report["room_versions"] == json!([1, 2])
            && report["games"] == json!(["emberford", "alder", "race"])
            && report["routes"] == json!(["direct", "relay"])
            && report["source"].as_str().is_some_and(|s| s.len() == 64),
        "Unexpected room capabilities"
    );
    Ok(report)
}

fn check(dir: &Path) -> Result<Value> {
    let report = capabilities(dir)?;
    let alder: Value =
        serde_json::from_slice(&run(client(dir, "taktvale-alder").args(["inspect", "0"]))?)?;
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
    Ok(json!({"capabilities":report,"initial":alder["world"]["state"]}))
}

pub(super) fn install(dir: &Path) -> Result<Value> {
    if cfg!(windows) {
        fs::write(dir.join("Start.cmd"), START)?;
    }
    fs::write(dir.join("START-HERE.md"), include_str!("ONLINE.md"))?;
    check(dir)
}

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

    fn send(&mut self, line: &str) -> Result<()> {
        let input = self.child.stdin.as_mut().context("Room input closed")?;
        writeln!(input, "{line}")?;
        input.flush()?;
        Ok(())
    }
    fn stop(&mut self) -> Result<Value> {
        self.send("stop")?;
        let report = self.read("stopped")?;
        self.finish()?;
        Ok(report)
    }
    fn row(&self) -> Result<Value> {
        Ok(serde_json::from_str(
            &self.events.recv_timeout(Duration::from_secs(30))?,
        )?)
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

#[cfg(windows)]
fn exercise_room(dir: &Path, out: &Path, private: &Path) -> Result<()> {
    let drawn = run(client(dir, "taktvale-emberford").arg("smoke"))?;
    let drawn: Value = serde_json::from_slice(drawn.split(|&b| b == b'\n').next().unwrap_or(&[]))?;
    ensure!(drawn["presented"] == 9, "Emberford drew too little");
    let keys = private.join("room");
    run(client(dir, ENTRY)
        .args(["provision", "alder", "2"])
        .arg(&keys))?;
    let mut host = Peer::launch(
        client(dir, ENTRY)
            .arg("host")
            .arg(keys.join("host"))
            .arg(out.join("village"))
            .args(["--listen", "127.0.0.1:0"]),
    )?;
    let ready = host.read("hosting")?;
    let endpoint = ready["endpoint"]
        .as_str()
        .context("Missing room endpoint")?;
    for seat in [1, 2] {
        let mut player = Peer::launch(
            client(dir, ENTRY)
                .arg("play")
                .arg(keys.join(format!("player-{seat}")))
                .args(["--direct", endpoint, "--smoke"]),
        )?;
        ensure!(
            player.read("waiting")?["seat"] == seat,
            "Unexpected waiting player"
        );
        ensure!(
            player.row()?["presented"] == 9,
            "The player drew too little"
        );
        ensure!(
            player.row()?["role"] == json!({"builder":seat}),
            "The player took another seat"
        );
        ensure!(
            player.read("closed")?["seat"] == seat,
            "Unexpected departing player"
        );
        player.finish()?;
    }
    let stopped = host.stop()?;
    ensure!(
        stopped["drained"] == true && stopped["transport_errors"] == 0,
        "Expected two uninterrupted players"
    );
    Ok(())
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let meta: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    ensure!(meta["online"] == check(dir)?, "Inconsistent online kit");
    let world = out.join("alder");
    run(client(dir, "taktvale-camp")
        .arg("create")
        .arg(&world)
        .arg("--sample"))?;
    let village: Value = serde_json::from_slice(&run(client(dir, "taktvale-camp")
        .arg("inspect")
        .arg(world))?)?;
    ensure!(
        village["world"]["state"] == meta["online"]["initial"],
        "Initial village differs"
    );
    with_private(out, |private| {
        #[cfg(windows)]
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
