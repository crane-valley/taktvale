//! Exercise both installed settlement clients against a relayed room.
use super::*;
use std::io::Write;

impl Peer {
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

struct Builder {
    bridge: Peer,
    client: Peer,
    seat: u8,
}
impl Builder {
    fn join(dir: &Path, keys: &Path, address: &str, seat: u8) -> Result<Self> {
        let bridge = Peer::launch(
            payload::client(dir, ENTRY)
                .arg("join")
                .arg(keys.join(format!("player-{seat}")))
                .args(["--relay", address]),
        )?;
        let ready = bridge.read("waiting")?;
        ensure!(ready["seat"] == seat, "Builder assigned a different seat");
        let endpoint = format!(
            "127.0.0.1:{}",
            ready["port"].as_u64().context("Missing join port")?
        );
        let client = Peer::launch(payload::client(dir, "taktvale-camp").args([
            "join",
            &endpoint,
            &seat.to_string(),
        ]))?;
        let first = client.row()?;
        ensure!(
            first["clock"] == "race" && first["role"] == json!({"builder":seat}),
            "Invalid race seat"
        );
        Ok(Self {
            bridge,
            client,
            seat,
        })
    }
    fn submit(&mut self, request: Value, expected: &str) -> Result<Value> {
        self.client.send(&request.to_string())?;
        let reply = self.client.row()?;
        ensure!(
            reply["update"]["outcome"] == expected,
            "Unexpected race outcome for player {}",
            self.seat
        );
        Ok(reply)
    }
    fn leave(mut self) -> Result<()> {
        self.client.send(r#""leave""#)?;
        ensure!(
            self.client.row()?["left"] == json!({"builder":self.seat}),
            "Missing departure"
        );
        self.client.finish()?;
        ensure!(
            self.bridge.read("closed")?["seat"] == self.seat,
            "Missing bridge shutdown"
        );
        self.bridge.finish()
    }
}

pub(super) fn exercise(dir: &Path, out: &Path, private: &Path) -> Result<()> {
    let keys = private.join("contest");
    run(payload::client(dir, ENTRY)
        .args(["provision", "race", "2"])
        .arg(&keys))?;
    let mut relay = Peer::launch(
        payload::client(dir, ENTRY)
            .arg("relay")
            .arg(keys.join("relay"))
            .args(["--listen", "127.0.0.1:0"]),
    )?;
    let listening = relay.read("relaying")?;
    let endpoint = listening["endpoint"]
        .as_str()
        .context("Missing relay address")?;
    let mut host = Peer::launch(
        payload::client(dir, ENTRY)
            .arg("host")
            .arg(keys.join("host"))
            .arg(out.join("contest"))
            .args(["--relay", endpoint]),
    )?;
    ensure!(
        host.read("hosting")?["relayed"] == true,
        "Expected a relayed host"
    );
    let mut one = Builder::join(dir, &keys, endpoint, 1)?;
    one.submit(json!({"task":{"gather":100}}), "forbidden")?;
    let mut two = Builder::join(dir, &keys, endpoint, 2)?;
    let mut last = one.submit(json!({"task":{"gather":101}}), "applied")?;
    let timber = json!({"gather":100});
    let board = json!({"craft":"board"});
    for task in [
        &timber,
        &timber,
        &board,
        &json!({"craft":"axe"}),
        &timber,
        &timber,
        &board,
        &board,
    ] {
        ensure!(
            last["update"]["race"]["winner"].is_null(),
            "Race finished early"
        );
        last = one.submit(json!({"task":task}), "applied")?;
    }
    let other = two.submit(json!("sync"), "synced")?;
    ensure!(
        other["update"]["race"] == json!({"connected":3,"boards":[2,0],"axes":[1,0],"winner":1})
            && other["current"] == last["current"],
        "Builders disagree about the result"
    );
    one.leave()?;
    two.leave()?;
    let saved = host.stop()?;
    ensure!(
        saved["drained"] == true
            && saved["transport_errors"] == 0
            && saved["tip"] == last["current"]["tip"],
        "Race result missing from save"
    );
    relay.stop()?;
    Ok(())
}
