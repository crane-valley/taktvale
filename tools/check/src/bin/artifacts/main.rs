//! Generation-based retention for disposable builds in a private local directory.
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
    process::Command,
    time::{Duration, SystemTime},
};
use store::{Group, Receipt};

const USAGE: &str = "\
artifacts run ROOT cargo|stage GROUP KEY -- PROGRAM [ARG...]
artifacts plan|prune ROOT cargo|stage GROUP";
const GRACE: Duration = Duration::from_secs(24 * 60 * 60);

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
    })
}

fn run(group: &Group, key: &str, program: &OsStr, args: &[OsString]) -> Result<()> {
    let data = group.begin(key)?;
    let mut cmd = Command::new(program);
    match group.kind {
        Kind::Cargo => {
            cmd.env("CARGO_TARGET_DIR", &data).args(args);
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
    eprintln!("Scratch directory: {}", data.display());
    let result = cmd.spawn().with_context(|| format!("Start {program:?}"));
    let status = match result {
        Ok(mut child) => child.wait()?,
        Err(e) => {
            if let Err(seal) = group.complete(key, SystemTime::now(), false) {
                eprintln!(
                    "Could not record failed launch in {}: {seal:#}",
                    data.display()
                );
            }
            return Err(e);
        }
    };
    let now = SystemTime::now();
    group
        .complete(key, now, status.success())
        .with_context(|| {
            format!(
                "Command exited with {status}. Could not seal {}",
                data.display()
            )
        })?;
    ensure!(
        status.success(),
        "Command failed ({status}). Retained {}",
        data.display()
    );
    match sweep(group, now, true) {
        Ok(report) => eprintln!("{}", serde_json::to_string(&report)?),
        Err(e) => eprintln!("Could not inspect scratch group: {e:#}"),
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    fn text(value: &OsStr) -> Result<&str> {
        value
            .to_str()
            .context("Expected a UTF-8 store path, kind, group or key")
    }
    match args.as_slice() {
        [op, root, kind, name, key, sep, program, rest @ ..] if op == "run" && sep == "--" => {
            let key = text(key)?;
            store::validate(key)?;
            let group = Group::open(
                Path::new(text(root)?),
                Kind::parse(text(kind)?)?,
                text(name)?,
                true,
            )?;
            run(&group, key, program, rest)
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
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}
