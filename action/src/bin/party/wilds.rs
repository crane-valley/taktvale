use super::{File, Path, Read, Result, Value};
use taktvale_expedition::wilds::{
    MAX_INPUT, Plan,
    network::{self, Broadcast, Follow},
    sleep::{self, Operation},
};

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [file, op, rest @ ..] = args else {
        return Err("Expected wilds PLAN OPERATION".into());
    };
    let mut bytes = Vec::new();
    File::open(file)?
        .take(MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)?;
    let plan = Plan::read(&bytes)?;
    match (op.as_str(), rest) {
        ("broadcast", [tip, stop, dir, port, slots]) => {
            use std::io::{self, Write};
            let slots = slots
                .split(',')
                .take(taktvale_expedition::wilds::MAX_PATHS + 1)
                .map(str::parse)
                .collect::<std::result::Result<Vec<u8>, _>>()?;
            let config = Broadcast {
                tip,
                stop: stop.parse()?,
                directory: Path::new(dir),
                port: port.parse()?,
                slots: &slots,
            };
            return Ok(network::broadcast(plan, config, |port, start| {
                let mut out = io::stdout().lock();
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"event":"listening","version":1,"port":port,"start":start,"slots":slots})
                )?;
                out.flush()
            })?);
        }
        ("follow", [tip, port, slot, tail @ ..]) => {
            let mut config = Follow {
                tip,
                port: port.parse()?,
                slot: slot.parse()?,
                track: None,
                forget_after: None,
            };
            let mut output = None;
            for pair in tail.chunks(2) {
                match pair {
                    [flag, id] if flag == "--track" && config.track.is_none() => {
                        config.track = Some(id.parse()?)
                    }
                    [flag, t] if flag == "--forget-after" && config.forget_after.is_none() => {
                        config.forget_after = Some(t.parse()?)
                    }
                    [flag, name] if flag == "--record" && output.is_none() && !name.is_empty() => {
                        let path = Path::new(name);
                        if path.try_exists()? {
                            return Err("Choose a new recording file".into());
                        }
                        output = Some(path);
                    }
                    _ => {
                        return Err(
                            "Expected --track ID, --forget-after TICK or --record NEW_FILE".into(),
                        );
                    }
                }
            }
            if let Some(path) = output {
                use std::io::Write;
                let (mut report, data) = network::record::follow(plan, config)?;
                let mut file = File::create_new(path)?;
                file.write_all(&data)?;
                file.sync_all()?;
                report["recorded_bytes"] = data.len().into();
                return Ok(report);
            }
            return Ok(network::follow(plan, config)?);
        }
        _ => {}
    }
    let (dir, operation) = match (op.as_str(), rest) {
        ("save", [stop, dir]) => (dir, Operation::Save(stop.parse()?)),
        ("advance", [tip, stop, dir]) => (
            dir,
            Operation::Advance {
                tip,
                stop: stop.parse()?,
            },
        ),
        ("inspect", [dir]) => (dir, Operation::Inspect),
        ("check", [dir]) => (dir, Operation::Check),
        ("region", [x, z, dir]) => (dir, Operation::Region([x.parse()?, z.parse()?])),
        _ => {
            return Err(concat!(
                "Use wilds PLAN save TICK NEW_DIR, advance TIP STOP DIR, inspect DIR, ",
                "check DIR, region X Z DIR, broadcast TIP STOP DIR PORT SLOTS ",
                "or follow TIP PORT SLOT [--track ID] [--forget-after TICK] [--record NEW_FILE]"
            )
            .into());
        }
    };
    Ok(sleep::run(plan, Path::new(dir), operation)?)
}
