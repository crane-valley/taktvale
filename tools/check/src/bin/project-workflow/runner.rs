//! Exercise checkout binaries selected by Cargo, even on a warm target.
use super::*;
use std::{
    io::Write,
    process::{ExitStatus, Stdio},
    thread,
    time::Duration,
};

pub fn output(cmd: &mut Command, input: Option<&Value>, code: i32) -> Result<Vec<u8>> {
    Ok(run(cmd, input, &[code])?.1)
}

pub(super) fn run(
    cmd: &mut Command,
    input: Option<&Value>,
    codes: &[i32],
) -> Result<(i32, Vec<u8>)> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .spawn()
        .with_context(|| format!("Start {cmd:?}"))?;
    let sent = input.map(|doc| {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(doc.to_string().as_bytes())
    });
    let reply = child.wait_with_output()?;
    ensure!(
        reply
            .status
            .code()
            .is_some_and(|code| codes.contains(&code)),
        "{cmd:?} returned {}, expected {codes:?}\n{}",
        reply.status,
        String::from_utf8_lossy(&reply.stdout[..reply.stdout.len().min(640)])
    );
    sent.transpose()?;
    Ok((reply.status.code().unwrap(), reply.stdout))
}

pub fn call(cmd: &mut Command, input: Option<&Value>, code: i32) -> Result<Value> {
    serde_json::from_slice(&output(cmd, input, code)?)
        .with_context(|| format!("Expected a single JSON document from {cmd:?}"))
}

pub struct Tools {
    pub checkout: PathBuf,
    pub artifacts: PathBuf,
    pub scratch: PathBuf,
    bins: BTreeMap<String, PathBuf>,
}

impl Tools {
    pub fn build(checkout: PathBuf, artifacts: PathBuf, scratch: PathBuf) -> Result<(Self, Value)> {
        let mut bins = BTreeMap::new();
        let mut builds = Vec::new();
        for (project, names) in [
            (
                "action",
                &["taktvale", "taktvale-party", "taktvale-camp"][..],
            ),
            ("action/settlement", &["taktvale-settlement-check"]),
            ("action/expedition", &["taktvale-expedition-check"]),
            ("formats/expedition", &["taktvale-expedition"]),
            ("viewer/alder-reach", &["taktvale-alder"]),
            ("viewer/bellback", &["taktvale-bellback"]),
            ("action", &["writer-test"]),
        ] {
            let test = names == ["writer-test"];
            let mut cmd = Command::new(env!("CARGO"));
            cmd.current_dir(checkout.join(project))
                .args(if test {
                    &["test", "--no-run", "--lib"][..]
                } else {
                    &["build", "--bins"]
                })
                .args([
                    "--release",
                    "--frozen",
                    "--message-format=json-render-diagnostics",
                ]);
            let started = Instant::now();
            let messages = output(&mut cmd, None, 0)?;
            let millis = ms(started);
            for line in messages
                .split(|b| *b == b'\n')
                .filter(|line| !line.is_empty())
            {
                let msg: Value = serde_json::from_slice(line)?;
                if msg["reason"] != "compiler-artifact" || msg["profile"]["test"] != test {
                    continue;
                }
                let Some(exe) = msg["executable"].as_str() else {
                    continue;
                };
                let name = if test {
                    "writer-test"
                } else {
                    string(&msg["target"]["name"])?
                };
                if names.contains(&name) {
                    ensure!(
                        Path::new(exe).is_file() && bins.insert(name.into(), exe.into()).is_none(),
                        "Missing or ambiguous output for {name}"
                    );
                }
            }
            ensure!(
                names.iter().all(|name| bins.contains_key(*name)),
                "Missing output from {project}"
            );
            builds.push(json!({"project":project,"binaries":names,"wall_ms":millis}));
        }
        Ok((
            Self {
                checkout,
                artifacts,
                scratch,
                bins,
            },
            json!(builds),
        ))
    }

    pub fn cmd(&self, name: &str) -> Command {
        Command::new(&self.bins[name])
    }
}

// Reap our children even when an assertion fails.
pub struct Client(pub std::process::Child);

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Client {
    pub fn start(cmd: &mut Command, stdout: Stdio) -> Result<Self> {
        Ok(Self(cmd.stdin(Stdio::piped()).stdout(stdout).spawn()?))
    }

    pub fn wait_bounded(&mut self, timeout: Duration, operation: &str) -> Result<ExitStatus> {
        let start = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            if start.elapsed() >= timeout {
                let _ = self.0.kill();
                self.0.wait()?;
                bail!("{operation} timed out after {timeout:?}");
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn send(&mut self, doc: &Value) -> Result<()> {
        self.0
            .stdin
            .as_mut()
            .context("Closed input")?
            .write_all(format!("{doc}\n").as_bytes())?;
        Ok(())
    }
}
