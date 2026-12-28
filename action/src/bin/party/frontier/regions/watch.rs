//! One local supervisor per voter. The child owns both network ports.
use super::{Path, Result, Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const SCAN: Duration = Duration::from_millis(200);
const HEARTBEAT: Duration = Duration::from_secs(1);
const TIMEOUT: Duration = Duration::from_secs(30);
const STABLE: Duration = Duration::from_secs(60);
const RESTARTS: u32 = 4;

struct Voter {
    process: Child,
    replies: Receiver<Value>,
    started: Instant,
    check: Instant,
    waiting: bool,
    observed: Value,
}

impl Drop for Voter {
    fn drop(&mut self) {
        // Closing the private pipe is the ordinary server shutdown protocol.
        drop(self.process.stdin.take());
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end {
            if !matches!(self.process.try_wait(), Ok(None)) {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        if self.process.try_wait().ok().flatten().is_none() {
            let _ = self.process.kill();
        }
        let _ = self.process.wait();
    }
}

impl Voter {
    fn start(
        command: &mut Command,
        member: &str,
        cluster: &str,
        transport: &str,
    ) -> Result<Option<Self>> {
        let (send, replies) = mpsc::sync_channel(2);
        let now = Instant::now();
        let mut voter = Self {
            process: command.spawn()?,
            replies,
            started: now,
            check: now,
            waiting: false,
            observed: Value::Null,
        };
        let mut output = BufReader::new(voter.process.stdout.take().unwrap());
        thread::Builder::new()
            .name("voter-replies".into())
            .spawn(move || {
                loop {
                    let mut line = vec![];
                    let Ok(1..=65536) = output.by_ref().take(65537).read_until(b'\n', &mut line)
                    else {
                        break;
                    };
                    let Ok(reply) = serde_json::from_slice(&line) else {
                        break;
                    };
                    if send.try_send(reply).is_err() {
                        break;
                    }
                }
            })?;
        let ready = voter.replies.recv_timeout(TIMEOUT)?;
        if ready["ok"] == false
            && ready["version"] == 1
            && ready["error"] == "frontier"
            && ready["message"] == "voter_trust_unconfirmed"
        {
            return Ok(None);
        }
        if ready["ok"] != true
            || ready["op"] != "ready"
            || ready["local"]["member"] != member
            || ready["local"]["cluster"] != cluster
            || ready["local"]["transport"] != transport
            || ready["local"].get("monitor").is_none()
        {
            return Err("voter_not_ready".into());
        }
        voter.observed = ready["local"].clone();
        voter.started = Instant::now();
        voter.check = voter.started + HEARTBEAT;
        Ok(Some(voter))
    }

    fn matches(&self, reply: &Value) -> bool {
        reply["local"]["member"] == self.observed["member"]
            && reply["local"]["cluster"] == self.observed["cluster"]
            && reply["local"]["transport"] == self.observed["transport"]
    }

    // The monitor is the only writer to the child. Never consume a heartbeat
    // as a decision or leave a late decision for the next heartbeat.
    fn certificate(&mut self, command: &[u8]) -> Option<Value> {
        let input = self.process.stdin.as_mut()?;
        input.write_all(command).ok()?;
        if !command.ends_with(b"\n") {
            input.write_all(b"\n").ok()?;
        }
        let reply = self.replies.recv_timeout(TIMEOUT).ok()?;
        if !self.matches(&reply) || !reply["ok"].is_boolean() {
            return None;
        }
        self.observed = reply["local"].clone();
        self.check = Instant::now() + HEARTBEAT;
        Some(reply)
    }

    fn healthy(&mut self) -> bool {
        if !matches!(self.process.try_wait(), Ok(None)) {
            return false;
        }
        let now = Instant::now();
        if self.waiting {
            match self.replies.try_recv() {
                Ok(mut reply) if reply["ok"] == true && self.matches(&reply) => {
                    self.observed = reply["local"].take();
                    self.waiting = false;
                    self.check = now + HEARTBEAT;
                }
                Err(TryRecvError::Empty) => return now < self.check,
                _ => return false,
            }
        }
        if now >= self.check {
            let input = self.process.stdin.as_mut().unwrap();
            if input.write_all(b"{\"op\":\"status\"}\n").is_err() {
                return false;
            }
            self.waiting = true;
            self.check = now + TIMEOUT;
        }
        true
    }
}

fn backoff(delay: Duration, failures: u32) -> Option<Duration> {
    (1..=RESTARTS)
        .contains(&failures)
        .then(|| (delay * (1 << (failures - 1))).min(Duration::from_secs(30)))
}

#[cfg(test)]
#[test]
fn backoff_is_bounded_and_stops() {
    let ms = Duration::from_millis(500);
    assert_eq!(
        (1..=5)
            .map(|n| backoff(ms, n).map(|t| t.as_millis()))
            .collect::<Vec<_>>(),
        [Some(500), Some(1000), Some(2000), Some(4000), None]
    );
    assert_eq!(
        backoff(Duration::from_secs(15), 4),
        Some(Duration::from_secs(30))
    );
}

fn running(voter: &Voter, generation: u64) -> Value {
    let local = &voter.observed;
    let mut status = json!({"phase":"running","generation":generation,"pid":voter.process.id(),
        "observed":{"head":local["head"],"slots":local["slots"],"owner":local["owner"],
            "monitor":local["monitor"],"rejoin":local["rejoin"],"transport":local["transport"]}});
    if let Some(trust) = local.get("voter_trust") {
        status["observed"]["voter_trust"] = trust.clone();
    }
    if let Some(profile) = local.get("profile") {
        status["observed"]["profile"] = profile.clone();
        status["observed"]["certificates"] = local["certificates"].clone();
    }
    status
}

struct Request {
    generation: u64,
    deadline: Instant,
    bytes: Vec<u8>,
    result: mpsc::SyncSender<Value>,
}

struct Watch<'a> {
    requests: Receiver<Request>,
    command: Command,
    member: &'a str,
    cluster: &'a str,
    transport: &'static str,
    delay: Duration,
    state: &'a Mutex<Value>,
}

impl Watch<'_> {
    fn supervise(&mut self, voter: Voter, stop: Receiver<()>) {
        let mut current = Some(voter);
        let mut generation = 1u64;
        let mut failures = 0;
        loop {
            if let Some(mut server) = current.take() {
                loop {
                    if !matches!(stop.recv_timeout(SCAN), Err(RecvTimeoutError::Timeout)) {
                        return;
                    }
                    let pending = server.waiting;
                    if !server.healthy() {
                        break;
                    }
                    if !server.waiting
                        && let Ok(request) = self.requests.try_recv()
                    {
                        if request.generation != generation || Instant::now() >= request.deadline {
                            continue;
                        }
                        let Some(reply) = server.certificate(&request.bytes) else {
                            break;
                        };
                        *self.state.lock().unwrap() = running(&server, generation);
                        let _ = request.result.try_send(reply);
                    } else if pending && !server.waiting {
                        *self.state.lock().unwrap() = running(&server, generation);
                    }
                }
                if server.started.elapsed() >= STABLE {
                    failures = 0;
                }
            }
            failures += 1;
            let Some(delay) = backoff(self.delay, failures) else {
                *self.state.lock().unwrap() = json!({"phase":"halted","generation":generation,
                    "message":"restart_limit"});
                return;
            };
            *self.state.lock().unwrap() = json!({"phase":"backoff","generation":generation,
                "attempt":failures,"delay_ms":delay.as_millis()});
            if !matches!(stop.recv_timeout(delay), Err(RecvTimeoutError::Timeout)) {
                return;
            }
            // After a crash a follower may need longer than the whole
            // restart budget to see its quorum. Keep the listener closed.
            let mut retry = Duration::from_secs(2);
            while let Ok(started) =
                Voter::start(&mut self.command, self.member, self.cluster, self.transport)
            {
                if let Some(next) = started {
                    generation += 1;
                    *self.state.lock().unwrap() = running(&next, generation);
                    current = Some(next);
                    break;
                }
                *self.state.lock().unwrap() = json!({"phase":"waiting_for_trust",
                    "generation":generation,"attempt":failures,"delay_ms":retry.as_millis()});
                if !matches!(stop.recv_timeout(retry), Err(RecvTimeoutError::Timeout)) {
                    return;
                }
                retry = (retry * 2).min(TIMEOUT);
            }
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Status {},
    Certificate {
        #[serde(rename = "head")]
        _head: String,
        #[serde(rename = "update")]
        _update: serde::de::IgnoredAny,
    },
}

fn forward(sender: &mpsc::SyncSender<Request>, status: &Value, bytes: Vec<u8>) -> Value {
    if status["phase"] != "running" || status["observed"]["profile"] != "players" {
        return json!({"ok":false,"version":1,"message":"certificate_control_unavailable"});
    }
    let (result, receiver) = mpsc::sync_channel(1);
    let request = Request {
        generation: status["generation"].as_u64().unwrap_or_default(),
        deadline: Instant::now() + TIMEOUT,
        bytes,
        result,
    };
    if sender.try_send(request).is_err() {
        return json!({"ok":false,"version":1,"message":"certificate_control_unavailable"});
    }
    receiver
        .recv_timeout(TIMEOUT * 2)
        .unwrap_or_else(|_| json!({"ok":false,"version":1,"message":"uncertain_vote"}))
}

fn control(
    state: &Mutex<Value>,
    member: &str,
    port: u16,
    sender: mpsc::SyncSender<Request>,
) -> Result<Value> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let snapshot = |op: &str| {
        json!({"ok":true,"version":1,"op":op,"member":member,
            "client_port":port,"voter":state.lock().unwrap().clone()})
    };
    let mut response = snapshot("ready");
    loop {
        writeln!(output, "{response}")?;
        output.flush()?;
        let mut bytes = vec![];
        if input.by_ref().take(4097).read_until(b'\n', &mut bytes)? == 0 {
            return Ok(json!({"version":1,"member":member}));
        }
        if bytes.len() > 4096 {
            return Err("command_limit".into());
        }
        response = match serde_json::from_slice(&bytes) {
            Ok(Control::Status {}) => snapshot("status"),
            Ok(Control::Certificate { .. }) => {
                let status = state.lock().unwrap().clone();
                forward(&sender, &status, bytes)
            }
            Err(_) => json!({"ok":false,"version":1,"message":"invalid_command"}),
        };
    }
}

pub(super) fn run(
    root: &Path,
    member: &str,
    group: &str,
    ports: [u16; 3],
    port: u16,
    cluster: &str,
    options: &[String],
) -> Result<Value> {
    let (options, tls, voters) = super::split_tls(options);
    let ms = match options {
        [] => 500,
        [flag, n] if flag == "--restart-ms" => n.parse::<u64>()?,
        _ => {
            return Err(
                "Expected [--restart-ms MS] [--tls IDENTITY_DIR [--voters TRUST_DIR]]".into(),
            );
        }
    };
    if !(250..=30000).contains(&ms) {
        return Err("Expected a delay of 250 to 30000 ms".into());
    }
    let mut command = Command::new(env::current_exe()?);
    command
        .args(["frontier", "regions", "serve"])
        .arg(root)
        .args([member, group])
        .args(ports.map(|p| p.to_string()))
        .args(["--auto-failover", "--client-port"])
        .arg(port.to_string())
        .arg(cluster)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    if let Some(dir) = tls {
        command.arg("--tls").arg(dir);
    }
    if let Some(trust) = voters {
        command.arg("--voters").arg(trust);
    }
    let transport = if tls.is_some() {
        "mtls-1.3"
    } else {
        "plaintext-loopback"
    };
    let voter = Voter::start(&mut command, member, cluster, transport)?.ok_or("voter_not_ready")?;
    let state = Mutex::new(running(&voter, 1));
    let (sender, requests) = mpsc::sync_channel(1);
    let mut watch = Watch {
        command,
        requests,
        member,
        cluster,
        transport,
        delay: Duration::from_millis(ms),
        state: &state,
    };
    thread::scope(|scope| {
        let (_lifetime, stop) = mpsc::channel();
        scope.spawn(move || watch.supervise(voter, stop));
        control(&state, member, port, sender)
    })
}
