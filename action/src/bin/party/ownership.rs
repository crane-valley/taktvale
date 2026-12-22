//! Exercise the same ownership timeline through offline and local host routes.
use super::{Host, MAX_TAKE_BYTES, Path, Result, Value};
use std::{fs::File, io::Read};
use taktvale_action::crossing::ownership::{Delivery, MAX_CONFIG, Operation, Schedule, Trial};

fn load(path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn run(path: &str, args: &[String]) -> Result<Value> {
    let [config, op, tail @ ..] = args else {
        return Err("Expected owners CONFIG COMMAND".into());
    };
    let index = tail
        .iter()
        .position(|value| value.starts_with("--"))
        .unwrap_or(tail.len());
    let (params, options) = tail.split_at(index);
    const OPERATIONS: &str = "Expected run | trace FIRST COUNT | save STOP NEW_DIR | \
        advance TIP STOP DIR | inspect DIR | resume DIR";
    const OPTIONS: &str = "Use --workers 0..4, --delivery direct|reverse|late \
        --host offline|player|dedicated or --storage-metres 1|2|4|8|16|32|64";
    let action = match (op.as_str(), params) {
        ("run", []) => Operation::Run,
        ("trace", [first, count]) => Operation::Trace {
            first: first.parse()?,
            count: count.parse()?,
        },
        ("save", [t, dir]) => Operation::Create {
            stop: t.parse()?,
            dir: Path::new(dir),
        },
        ("advance", [tip, t, dir]) => Operation::Advance {
            tip,
            stop: t.parse()?,
            dir: Path::new(dir),
        },
        ("inspect", [dir]) => Operation::Inspect(Path::new(dir)),
        ("resume", [dir]) => Operation::Resume(Path::new(dir)),
        _ => return Err(OPERATIONS.into()),
    };
    let mut schedule = Schedule::default();
    let mut storage = None;
    let mut seen = std::collections::BTreeSet::new();
    for pair in options.chunks(2) {
        let [flag, arg] = pair else {
            return Err("Missing ownership option value".into());
        };
        if !seen.insert(flag) {
            return Err("Duplicate ownership option".into());
        }
        match (flag.as_str(), arg.as_str()) {
            ("--workers", n) => schedule.workers = n.parse()?,
            ("--storage-metres", n) => storage = Some(n.parse()?),
            ("--delivery", "direct") => schedule.delivery = Delivery::Direct,
            ("--delivery", "reverse") => schedule.delivery = Delivery::Reverse,
            ("--delivery", "late") => schedule.delivery = Delivery::Late,
            ("--host", "offline") => schedule.host = Host::Offline,
            ("--host", "player") => schedule.host = Host::Player,
            ("--host", "dedicated") => schedule.host = Host::Dedicated,
            _ => return Err(OPTIONS.into()),
        }
    }
    let trial = Trial::read(&load(path, MAX_TAKE_BYTES)?, &load(config, MAX_CONFIG)?)?;
    Ok(match storage {
        Some(metres) => trial.partitioned(action, schedule, metres)?,
        None => trial.run(action, schedule)?,
    })
}
