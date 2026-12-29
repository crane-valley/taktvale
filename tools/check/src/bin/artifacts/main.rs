//! Generation-based retention for disposable builds in a private local directory.
mod project;
mod retire;
mod store;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode, ExitStatus},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime},
};
use store::{Group, Receipt};

const USAGE: &str = "\
artifacts run ROOT cargo|stage GROUP KEY -- PROGRAM [ARG...]
artifacts plan|prune ROOT cargo|stage GROUP
artifacts retire ROOT cargo GROUP KEY COMPLETION_ID [--unused]
artifacts recover ROOT cargo GROUP KEY --writers-stopped
artifacts project ROOT CHECKOUT quick|check|viewer|build-report|localize|consumer|workflow|package|playkit [ARG...]";
const GRACE: Duration = Duration::from_secs(24 * 60 * 60);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Cargo,
    Stage,
}

impl Kind {
    fn parse(s: &str) -> Result<Self> {
        match s {
            "cargo" => Ok(Self::Cargo),
            "stage" => Ok(Self::Stage),
            _ => bail!("{USAGE}"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Stage => "stage",
        }
    }
}

#[derive(Debug, Serialize)]
struct Entry {
    key: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    logical_bytes: Option<u64>,
    #[serde(skip)]
    receipt: Option<Receipt>,
}

#[derive(Serialize)]
struct Report<'a> {
    format: &'static str,
    group: &'a Path,
    applied: bool,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completion: Option<retire::Completion>,
}

fn sweep(group: &Group, now: SystemTime, apply: bool) -> Result<Report<'_>> {
    sweep_with(group, now, apply, |key, receipt| {
        group.discard(key, receipt)
    })
}

fn sweep_with(
    group: &Group,
    now: SystemTime,
    apply: bool,
    discard: impl Fn(&str, &Receipt) -> Result<()>,
) -> Result<Report<'_>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(&group.path)? {
        let filename = entry?.file_name();
        // Invalid names map to non-ASCII and always fail key validation.
        let name = filename.to_string_lossy();
        let Some(key) = name.strip_prefix("g-") else {
            continue;
        };
        let mut status = "protected";
        let (receipt, reason) = match group.inspect(key) {
            Ok(r) => (Some(r), None),
            Err(e) => {
                if e.is::<store::InterruptedRemoval>() {
                    status = "cleanup-failed";
                }
                (None, Some(format!("{e:#}")))
            }
        };
        entries.push(Entry {
            key: key.to_owned(),
            status,
            reason,
            logical_bytes: receipt.as_ref().map(|r| r.bytes),
            receipt,
        });
    }
    // Count only complete, unchanged generations toward the reusable cache floor.
    let mut times: Vec<_> = entries
        .iter()
        .filter_map(|e| e.receipt.as_ref())
        .filter(|r| r.success)
        .map(|r| r.finished)
        .filter(|&time| time <= now)
        .collect();
    times.sort_unstable_by(|a, b| b.cmp(a));
    entries.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    for entry in &mut entries {
        let Some(receipt) = &entry.receipt else {
            continue;
        };
        if !receipt.success {
            entry.reason = Some("Command failed".into());
            continue;
        }
        let Ok(age) = now.duration_since(receipt.finished) else {
            entry.reason = Some("Completion time is in the future".into());
            continue;
        };
        if group.kind == Kind::Cargo && times.get(1).is_none_or(|&cut| receipt.finished >= cut) {
            entry.status = "recent-generation";
        } else if age < GRACE {
            entry.status = "grace-period";
        } else if apply {
            match discard(&entry.key, receipt) {
                Ok(()) => entry.status = "removed",
                Err(e) => {
                    entry.status = "cleanup-failed";
                    entry.reason = Some(format!("{e:#}"));
                }
            }
        } else {
            entry.status = "eligible";
        }
    }
    Ok(Report {
        format: "taktvale.artifacts.v1",
        group: &group.path,
        applied: apply,
        entries,
        completion: None,
    })
}

#[derive(Debug)]
struct UnknownExit;

impl std::fmt::Display for UnknownExit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Could not wait for child. Inspect unfinished generations before reuse")
    }
}

fn child_command(program: &OsStr) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_remove("TAKTVALE_STAGE")
        .env_remove("CARGO_BUILD_BUILD_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
    cmd
}

fn check_interrupt() -> Result<()> {
    ensure!(!INTERRUPTED.load(Ordering::SeqCst), "Command interrupted");
    Ok(())
}

fn launch(command: &mut Command) -> Result<ExitStatus> {
    check_interrupt()?;
    let status = command
        .spawn()
        .with_context(|| format!("Start {:?}", command.get_program()))?
        .wait()
        .context(UnknownExit)?;
    check_interrupt()?;
    Ok(status)
}

fn managed(
    group: &Group,
    key: &str,
    job: impl FnOnce(&Path) -> Result<ExitStatus>,
) -> Result<ExitStatus> {
    check_interrupt()?;
    let group_path = group.path.to_str().context("Expected a UTF-8 group path")?;
    let (data, created) = group.start(key)?;
    if created && group.kind == Kind::Cargo {
        eprintln!(
            "{}",
            serde_json::json!({
                "format": "taktvale.cargo-created.v1",
                "group": group_path,
                "key": key,
            })
        );
    }
    eprintln!("Scratch directory: {}", data.display());
    #[cfg(target_os = "linux")]
    let result = group.writer(key).and_then(|_writer| job(&data));
    #[cfg(not(target_os = "linux"))]
    let result = job(&data);
    // A child whose exit could not be observed may still be writing.
    if result.as_ref().is_err_and(|e| e.is::<UnknownExit>()) {
        return result;
    }
    let now = SystemTime::now();
    if !result.as_ref().is_ok_and(ExitStatus::success) {
        if let Err(e) = group.complete(key, now, false) {
            eprintln!("Could not record failure in {}: {e:#}", data.display());
        }
        if let Ok(status) = &result {
            eprintln!("Command failed ({status}). Retained {}", data.display());
        }
        return result;
    }
    group
        .complete(key, now, true)
        .with_context(|| format!("Command succeeded. Could not seal {}", data.display()))?;
    match sweep(group, now, true) {
        Ok(mut report) => {
            if group.kind == Kind::Cargo {
                match retire::completion(&report, key, created) {
                    Ok(completion) => report.completion = completion,
                    Err(e) => eprintln!("Could not identify the completed build: {e:#}"),
                }
            }
            eprintln!("{}", serde_json::to_string(&report)?);
        }
        Err(e) => eprintln!("Could not inspect scratch group: {e:#}"),
    }
    result
}

fn run(group: &Group, key: &str, program: &OsStr, args: &[OsString]) -> Result<ExitStatus> {
    let mut cmd = child_command(program);
    managed(group, key, |data| {
        match group.kind {
            Kind::Cargo => {
                cmd.env("CARGO_TARGET_DIR", data).args(args);
            }
            Kind::Stage => {
                let output = group.product(key);
                eprintln!("Retained package directory: {}", output.display());
                cmd.env("TAKTVALE_STAGE", &output)
                    .env("CARGO_TARGET_DIR", data.join("target"));
                for arg in args {
                    if arg == "{stage}" {
                        cmd.arg(&output);
                    } else {
                        cmd.arg(arg);
                    }
                }
            }
        }
        launch(&mut cmd)
    })
}

fn exit_code(status: ExitStatus) -> ExitCode {
    let code = status.code();
    #[cfg(unix)]
    let code = code.or_else(|| {
        use std::os::unix::process::ExitStatusExt;
        status.signal().map(|signal| 128 + signal)
    });
    code.and_then(|n| u8::try_from(n).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from)
}

fn main() -> Result<ExitCode> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args
        .first()
        .is_some_and(|op| op == "project" || op == "run")
    {
        // The terminal also interrupts the foreground child. Stay alive
        // until wait returns and the generation can be marked failed.
        ctrlc::set_handler(|| {
            if INTERRUPTED.swap(true, Ordering::SeqCst) {
                std::process::exit(130);
            }
        })?;
    }
    let result = dispatch(&args);
    if INTERRUPTED.load(Ordering::SeqCst) {
        if let Err(error) = result {
            eprintln!("{error:#}");
        }
        return Ok(ExitCode::from(130));
    }
    result
}

fn dispatch(args: &[OsString]) -> Result<ExitCode> {
    fn text(value: &OsStr) -> Result<&str> {
        value
            .to_str()
            .context("Expected a UTF-8 store path, kind, group or key")
    }
    match args {
        [op, root, checkout, task, rest @ ..] if op == "project" => project::run(
            Path::new(text(root)?),
            Path::new(checkout),
            text(task)?,
            rest,
        )
        .map(exit_code),
        [op, root, kind, name, key, sep, program, rest @ ..] if op == "run" && sep == "--" => {
            let key = text(key)?;
            store::validate(key)?;
            let group = Group::open(
                Path::new(text(root)?),
                Kind::parse(text(kind)?)?,
                text(name)?,
                true,
            )?;
            run(&group, key, program, rest).map(exit_code)
        }
        [op, root, kind, name, key, id, rest @ ..] if op == "retire" && kind == "cargo" => {
            let apply = match rest {
                [] => false,
                [flag] if flag == "--unused" => true,
                _ => bail!("{USAGE}"),
            };
            let group = Group::open(Path::new(text(root)?), Kind::Cargo, text(name)?, false)?;
            let report = retire::select(&group, text(key)?, text(id)?, apply)?;
            println!("{}", serde_json::to_string(&report)?);
            Ok(ExitCode::SUCCESS)
        }
        [op, root, kind, name, key, confirmation]
            if op == "recover" && kind == "cargo" && confirmation == "--writers-stopped" =>
        {
            let group = Group::open(Path::new(text(root)?), Kind::Cargo, text(name)?, false)?;
            group.recover(text(key)?)?;
            eprintln!("Recorded the interrupted build as failed. Retry with the same key.");
            Ok(ExitCode::SUCCESS)
        }
        [op, root, kind, name] if op == "plan" || op == "prune" => {
            let group = Group::open(
                Path::new(text(root)?),
                Kind::parse(text(kind)?)?,
                text(name)?,
                false,
            )?;
            let report = sweep(&group, SystemTime::now(), op == "prune")?;
            println!("{}", serde_json::to_string(&report)?);
            ensure!(
                op == "plan" || !report.entries.iter().any(|e| e.status == "cleanup-failed"),
                "Some generations could not be removed"
            );
            Ok(ExitCode::SUCCESS)
        }
        _ => bail!("{USAGE}"),
    }
}
