use anyhow::{Context, Result, ensure};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    param::page_size,
    pipe::fcntl_setpipe_size,
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn command(path: &Path, seconds: u32) -> Command {
    let mut cmd = Command::new("timeout");
    cmd.arg("--kill-after=1")
        .arg(seconds.to_string())
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    cmd
}

pub fn exchange(path: &Path, input: &[u8], code: i32, limit: usize) -> Result<Vec<u8>> {
    let mut child = command(path, if limit > 65536 { 60 } else { 5 })
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| path.display().to_string())?;
    let mut tx = child.stdin.take().unwrap();
    let mut output = Vec::new();
    let mut errors = Vec::new();
    thread::scope(|scope| -> Result<()> {
        let sender = scope.spawn(move || tx.write_all(input));
        child
            .stdout
            .take()
            .unwrap()
            .take((limit + 1) as u64)
            .read_to_end(&mut output)?;
        child
            .stderr
            .take()
            .unwrap()
            .take(4096)
            .read_to_end(&mut errors)?;
        let status = child.wait()?;
        ensure!(
            status.code() == Some(code) && errors.is_empty() && output.len() <= limit,
            "{}: {status}, {} bytes, {}",
            path.display(),
            output.len(),
            String::from_utf8_lossy(&errors)
        );
        sender.join().unwrap()?;
        Ok(())
    })?;
    Ok(output)
}

pub fn expect(path: &Path, input: &[u8], code: i32, want: &[u8]) -> Result<()> {
    let got = exchange(path, input, code, want.len())?;
    ensure!(
        got == want,
        "{}: unexpected reply for {} bytes",
        path.display(),
        input.len()
    );
    Ok(())
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn open_input(path: &Path, data: &[u8], expected: &[u8]) -> Result<()> {
    let mut child = Running(command(path, 5).spawn()?);
    let mut tx = child.0.stdin.take().unwrap();
    for byte in data {
        tx.write_all(&[*byte])?;
    }
    let mut got = vec![0; expected.len()];
    let mut rx = child.0.stdout.take().unwrap();
    rx.read_exact(&mut got)?;
    drop(tx);
    ensure!(rx.read(&mut [0])? == 0, "Unexpected extra data");
    ensure!(
        child.0.wait()?.success() && got == expected,
        "Worker must reply before EOF"
    );
    Ok(())
}

pub fn pipes(path: &Path, short: bool) -> Result<Value> {
    let mut child = Running(command(path, if short { 260 } else { 1285 }).spawn()?);
    let mut tx = child.0.stdin.take().unwrap();
    let mut rx = child.0.stdout.take().unwrap();
    let size = fcntl_setpipe_size(&tx, page_size())?;
    fcntl_setfl(&tx, fcntl_getfl(&tx)? | OFlags::NONBLOCK)?;
    fcntl_setfl(&rx, fcntl_getfl(&rx)? | OFlags::NONBLOCK)?;
    let count = if short { 1000u32 } else { 256 };
    let mut frame = vec![0];
    if short {
        frame.extend([0; 4]);
        frame.extend((0..=255u8).cycle().take((size / 256 + 1) * 256));
    }
    let mut buffer = vec![0; frame.len()];
    let (mut reads, mut writes) = (0, 0);
    let (mut first, mut warm) = (0.0, 0.0f64);
    for seq in 0..count {
        frame[0] = seq as u8;
        if short {
            frame[1..5].copy_from_slice(&seq.to_le_bytes());
        }
        let (mut sent, mut received) = (0, 0);
        let previous = (reads, writes);
        let start = Instant::now();
        let deadline = start + Duration::from_millis(if !short || seq == 0 { 5000 } else { 250 });
        while received < frame.len() {
            let left = deadline
                .checked_duration_since(Instant::now())
                .context("Pipe deadline")?;
            // Observe a reply to the first byte before making a write larger than the pipe.
            let limit = if received == 0 { 1 } else { frame.len() };
            let mut fds = [
                PollFd::new(&rx, PollFlags::IN),
                PollFd::new(&tx, PollFlags::OUT),
            ];
            let active = if sent < limit { 2 } else { 1 };
            ensure!(
                poll(&mut fds[..active], Some(&Timespec::try_from(left)?))? > 0,
                "Pipe timeout at {seq}"
            );
            let (readable, writable) = (!fds[0].revents().is_empty(), !fds[1].revents().is_empty());
            if writable {
                let n = tx.write(&frame[sent..limit])?;
                ensure!(n > 0, "Zero write");
                sent += n;
                if sent < limit {
                    writes += 1;
                }
            }
            if readable {
                let n = rx.read(&mut buffer[received..])?;
                received += n;
                ensure!(
                    n > 0
                        && received <= sent
                        && buffer[received - n..received] == frame[received - n..received],
                    "Pipe mismatch at exchange {seq}"
                );
                if received < frame.len() {
                    reads += 1;
                }
            }
        }
        let finish = Instant::now();
        ensure!(finish <= deadline, "Late reply at {seq}");
        ensure!(
            !short || (reads > previous.0 && writes > previous.1),
            "No short transfer at {seq}"
        );
        let ms = (finish - start).as_secs_f64() * 1000.;
        if seq == 0 {
            first = ms
        } else {
            warm = warm.max(ms)
        }
    }
    drop(tx);
    let mut eof = [PollFd::new(&rx, PollFlags::IN)];
    ensure!(
        poll(&mut eof, Some(&Timespec::try_from(Duration::from_secs(5))?))? > 0
            && rx.read(&mut [0])? == 0,
        "Expected clean EOF"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.0.try_wait()?.is_none() {
        ensure!(Instant::now() < deadline, "Worker did not exit");
        thread::sleep(Duration::from_millis(1));
    }
    ensure!(child.0.wait()?.success(), "Pipe child failed");
    Ok(
        json!({"exchanges":count,"bytes_each":frame.len(),"pipe_capacity":size,
        "short_host_reads":reads,"short_host_writes":writes,"first_ms":first,"max_warm_ms":warm}),
    )
}

pub fn probes(dir: &Path) -> Result<Value> {
    let mut body: Vec<_> = (0..=255u8).cycle().take(256 * 33).collect();
    body.extend([0, 255]);
    for name in ["cat", "echo"] {
        expect(&dir.join(name), &[], 0, &[])?;
        expect(&dir.join(name), &body, 0, &body)?;
    }
    expect(&dir.join("motion"), &[], 0, &[])?;
    let echo = dir.join("echo");
    let report = pipes(&echo, false)?;
    let bad = command(&echo, 5)
        .stdin(File::create("/dev/null")?)
        .output()?;
    ensure!(
        bad.status.code() == Some(1) && bad.stdout.is_empty(),
        "Bad read control"
    );
    let mut bad = command(&echo, 5).stdout(File::open("/dev/null")?).spawn()?;
    bad.stdin.take().unwrap().write_all(b"x")?;
    ensure!(bad.wait()?.code() == Some(1), "Bad write control");
    Ok(report)
}

#[test]
fn live_linux_control() {
    let path = Path::new("/bin/cat");
    pipes(path, false).unwrap();
    pipes(path, true).unwrap();
}

/// A single writer and a single in-flight frame per worker.
pub struct Pipe {
    process: Running,
    tx: std::process::ChildStdin,
    rx: std::process::ChildStdout,
}

impl Pipe {
    pub fn start(path: &Path) -> Result<Self> {
        let mut process = Running(
            Command::new(path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?,
        );
        let tx = process.0.stdin.take().unwrap();
        let rx = process.0.stdout.take().unwrap();
        fcntl_setfl(&tx, fcntl_getfl(&tx)? | OFlags::NONBLOCK)?;
        fcntl_setfl(&rx, fcntl_getfl(&rx)? | OFlags::NONBLOCK)?;
        Ok(Self { process, tx, rx })
    }

    pub fn exchange(&mut self, frame: &[u8; 246], deadline: Instant) -> Result<[u8; 400]> {
        let mut response = [0; 400];
        let (mut sent, mut got) = (0, 0);
        while got < response.len() {
            let left = deadline
                .checked_duration_since(Instant::now())
                .context("Worker deadline")?;
            if sent < frame.len() {
                let mut fd = [PollFd::new(&self.tx, PollFlags::OUT)];
                ensure!(
                    poll(&mut fd, Some(&Timespec::try_from(left)?))? > 0,
                    "Write timeout"
                );
                let n = self.tx.write(&frame[sent..])?;
                ensure!(n > 0, "Zero write");
                sent += n;
            } else {
                let mut fd = [PollFd::new(&self.rx, PollFlags::IN)];
                ensure!(
                    poll(&mut fd, Some(&Timespec::try_from(left)?))? > 0,
                    "Read timeout"
                );
                let n = self.rx.read(&mut response[got..])?;
                ensure!(n > 0, "Short reply");
                got += n;
            }
        }
        ensure!(
            Instant::now() <= deadline && self.process.0.try_wait()?.is_none(),
            "Late reply or worker exit"
        );
        Ok(response)
    }
    pub fn terminate(&mut self) -> Result<()> {
        self.process.0.kill()?;
        self.process.0.wait()?;
        Ok(())
    }
}
