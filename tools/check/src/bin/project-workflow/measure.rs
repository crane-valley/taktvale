//! Measure a fresh project server after it has returned a complete replay.
//! Keeping the session open makes its OS high-water mark readable on both hosts.
use super::*;
use runner::Client;
use std::{
    io::{BufRead, BufReader},
    process::Stdio,
    sync::mpsc,
    thread,
    time::Duration,
};

#[cfg(target_os = "linux")]
fn peak(pid: u32) -> Result<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status"))?;
    let kb = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|s| s.trim().strip_suffix(" kB"))
        .context("No high-water mark")?;
    Ok(kb.parse::<u64>()? * 1024)
}

#[cfg(windows)]
fn peak(pid: u32) -> Result<u64> {
    let shell = PathBuf::from(env::var_os("SystemRoot").context("No system root")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let bytes = runner::output(
        Command::new(shell).args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("(Get-Process -Id {pid} -ErrorAction Stop).PeakWorkingSet64"),
        ]),
        None,
        0,
    )?;
    Ok(std::str::from_utf8(&bytes)?.trim().parse()?)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn peak(_: u32) -> Result<u64> {
    bail!("Unsupported measurement host")
}

pub fn server(case: &Case<'_>, replay: &Value) -> Result<Value> {
    let start = Instant::now();
    let mut child = Client::start(
        case.tools.cmd("taktvale").args(["mcp", "--projects"]),
        Stdio::piped(),
    )?;
    let stdout = child.0.stdout.take().context("Missing server output")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let read = |id: u32| -> Result<Value> {
        let line = rx.recv_timeout(Duration::from_secs(30))??;
        let reply: Value = serde_json::from_str(&line)?;
        ensure!(
            reply["id"] == id && reply["jsonrpc"] == "2.0" && reply.get("error").is_none(),
            "Project server failed at request {id}"
        );
        Ok(reply["result"].clone())
    };
    child.send(&json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"project-workflow","version":"1"}}}))?;
    ensure!(
        read(1)?["protocolVersion"] == "2025-11-25",
        "Unsupported protocol"
    );
    let startup = ms(start);
    child.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    let check = Instant::now();
    child.send(
        &json!({"jsonrpc":"2.0","method":"tools/call","id":2,"params":{
        "name":"taktvale_project_check","arguments":{"request":case.request()}}}),
    )?;
    let result = read(2)?;
    let elapsed = ms(check);
    ensure!(
        result["isError"] == false && &result["structuredContent"] == replay,
        "MCP and CLI replay differ or result is incomplete"
    );
    let bytes = peak(child.0.id())?;
    ensure!(bytes > 0, "No server memory measurement");
    child.0.stdin.take();
    ensure!(
        matches!(
            rx.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ) && child
            .wait_bounded(Duration::from_secs(10), "MCP shutdown")?
            .success(),
        "Unclean server exit"
    );
    Ok(json!({"mcp_start_ms":startup,"mcp_replay_ms":elapsed,"mcp_peak_resident_bytes":bytes}))
}
