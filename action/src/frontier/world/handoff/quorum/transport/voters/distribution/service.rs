//! Bound each poll independently of how many distribution routes are up.
use super::super::super::{Channel, tls::distribution::TIMEOUT};
use super::{Client, Result, invalid};
use crate::party::address;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    net::TcpStream,
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

pub(super) fn validate_routes(ports: &[u16], poll_ms: u64) -> Result<()> {
    if !(250..=5000).contains(&poll_ms)
        || ports
            .iter()
            .enumerate()
            .any(|(i, port)| *port == 0 || ports[..i].contains(port))
    {
        return Err(invalid("invalid_distribution_route"));
    }
    Ok(())
}

pub(super) fn connect(client: &Client, port: u16, index: usize, end: Instant) -> Result<Channel> {
    let budget = end
        .checked_duration_since(Instant::now())
        .ok_or_else(|| invalid("distribution_timeout"))?;
    let tcp = TcpStream::connect_timeout(&address(port).into(), budget)?;
    client.connect(tcp, end, index)
}

pub(super) fn query_all<T: Send + Default>(query: impl Fn(usize, Instant) -> T + Sync) -> [T; 3] {
    let end = Instant::now() + TIMEOUT;
    thread::scope(|scope| {
        let spawn = |i| {
            let q = &query;
            thread::Builder::new()
                .spawn_scoped(scope, move || q(i, end))
                .ok()
        };
        let first = spawn(0);
        let second = spawn(1);
        let third = query(2, end);
        let [a, b] = [first, second].map(|t| t.and_then(|h| h.join().ok()).unwrap_or_default());
        [a, b, third]
    })
}

pub(super) fn control(
    mut input: impl BufRead,
    mut output: impl Write,
    status: impl Fn() -> Result<Value>,
) -> Result<Value> {
    let ready = json!({"version":1,"op":"ready","ok":true,"local":status()?});
    writeln!(output, "{ready}")?;
    output.flush()?;
    loop {
        let mut line = Vec::new();
        if input.by_ref().take(4097).read_until(b'\n', &mut line)? == 0 {
            return Ok(json!({"version":1,"local":status()?}));
        }
        if line.len() > 4096 {
            return Err(invalid("command_limit"));
        }
        let reply = if serde_json::from_slice::<Value>(&line).ok() == Some(json!({"op":"status"})) {
            json!({"version":1,"op":"status","ok":true,"local":status()?})
        } else {
            json!({"version":1,"ok":false,"message":"invalid_command"})
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
}

pub(super) fn periodic(
    input: impl BufRead,
    output: impl Write,
    poll_ms: u64,
    initial: Value,
    mut sample: impl FnMut() -> Value + Send,
    inspect: impl Fn(&mut Value),
) -> Result<Value> {
    let status = Mutex::new(initial);
    let (stop, wait) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let shared = &status;
        scope.spawn(move || {
            loop {
                let report = sample();
                let Ok(mut current) = shared.lock() else {
                    break;
                };
                *current = report;
                drop(current);
                if !matches!(
                    wait.recv_timeout(Duration::from_millis(poll_ms)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        });
        let result = control(input, output, || {
            let mut report = status
                .lock()
                .map_err(|_| invalid("restart_trust_service"))?
                .clone();
            inspect(&mut report);
            Ok(report)
        });
        drop(stop);
        result
    })
}
