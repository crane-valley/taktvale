use anyhow::{Context, Result, ensure};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
};
use std::{
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    time::Instant,
};

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A single writer and a single in-flight frame per worker.
pub struct Pipe {
    process: Running,
    tx: std::process::ChildStdin,
    rx: std::process::ChildStdout,
}

impl Pipe {
    pub fn pid(&self) -> u32 {
        self.process.0.id()
    }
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
