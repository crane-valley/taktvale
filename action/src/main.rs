mod artifact;
mod commands;
mod compare;
mod mcp;
#[path = "mcp/message.rs"]
mod message;
mod scenario;
mod windup;

use scenario::{Fault, Scenario, playtest, reduce::MAX_ATTEMPTS};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::process::ExitCode;

const SAMPLE: &str = include_str!("../examples/crossfire.json");
const SCHEMA: &str = include_str!("../scenario.schema.json");
const MAX_BYTES: u64 = 65536;

fn read_input(input: impl Read, limit: u64) -> Result<Vec<u8>, Fault> {
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Fault::new("input_read"))?;
    if bytes.len() as u64 > limit {
        return Err(Fault::input_limit(limit));
    }
    Ok(bytes)
}

enum Access {
    Store {
        root: String,
        grant: std::cell::Cell<Option<String>>,
    },
    Direct,
    ReadOnly,
    Approved {
        operation: &'static str,
        id: String,
    },
}

impl Access {
    fn check(&self, op: &str, proposed: &str) -> Result<(), Fault> {
        match self {
            Self::Direct => Ok(()),
            Self::Approved { operation, id } if *operation == op && proposed == id => Ok(()),
            _ => Err(Fault::new("write_denied")),
        }
    }
}

fn execute(mut args: Vec<String>, input: impl Read, access: &Access) -> Result<(u8, Value), Fault> {
    if args.first().is_some_and(|op| op == "project") {
        return scenario::project::execute(&args[1..], input, access);
    }
    if args.first().is_some_and(|op| op == "crossing") {
        return scenario::crossing::execute(args, input);
    }
    if args.first().is_some_and(|op| op == "frontier") {
        return scenario::frontier::execute(args, input);
    }
    if args.first().is_some_and(|op| op == "wilds") {
        return scenario::wilds::execute(args, input);
    }
    if args.first().is_some_and(|op| op == "camp") {
        return scenario::camp::execute(args, input);
    }
    if args.first().is_some_and(|op| op == "hunt") {
        return scenario::hunt::execute(args, input);
    }
    if args.first().is_some_and(|op| op == "room3") {
        use scenario::room3;
        use taktvale_action::room3::SAMPLE;
        let sample = args.last().is_some_and(|arg| arg == "--sample");
        if sample {
            args.pop();
        }
        let inspect = match &args[1..] {
            [op] if op == "sample" && !sample => return Ok((0, room3::sample())),
            [op] if op == "schema" && !sample => return Ok((0, room3::description())),
            [op] if op == "compare" && !sample => {
                return room3::compare(&read_input(input, 2 * MAX_BYTES)?);
            }
            [op, x, y, z, tail @ ..] if op == "place" && tail.len() <= 1 => {
                let target = room3::destination([x, y, z])?;
                let start = room3::first_tick(tail.first().map_or("0", String::as_str))?;
                return if sample {
                    room3::place(SAMPLE.as_bytes(), target, start)
                } else {
                    room3::place(&read_input(input, MAX_BYTES)?, target, start)
                };
            }
            [op] if op == "run" => None,
            [op, tick] if op == "inspect" => {
                Some(tick.parse().map_err(|_| Fault::new("invalid_tick"))?)
            }
            _ => return Err(Fault::new("usage")),
        };
        return if sample {
            room3::run(SAMPLE.as_bytes(), inspect)
        } else {
            room3::run(&read_input(input, MAX_BYTES)?, inspect)
        };
    }
    if args.first().is_some_and(|op| op == "windup") {
        return windup::execute(&args[1..], input, access);
    }
    if args.first().is_some_and(|op| op == "playtest") {
        args.remove(0);
        let sample = args.last().is_some_and(|arg| arg == "--sample");
        if sample {
            args.pop();
        }
        let limit = match args.as_slice() {
            [] => playtest::DEFAULT_STEPS,
            [arg] => arg
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=playtest::MAX_STEPS).contains(n))
                .ok_or_else(|| Fault::new("invalid_limit"))?,
            _ => return Err(Fault::new("usage")),
        };
        let case = if sample {
            playtest::sample()?
        } else {
            Scenario::parse(&read_input(input, MAX_BYTES)?)?
        };
        return playtest::search(case, limit);
    }
    match args.as_slice() {
        [op] if op == "audit" => {
            return scenario::audit::run(&read_input(input, scenario::audit::MAX_BYTES)?);
        }
        [op] if op == "session" => return scenario::session::run(&read_input(input, MAX_BYTES)?),
        [op, flag] if op == "session" && flag == "--sample" => {
            return scenario::session::run(scenario::session::SAMPLE.as_bytes());
        }
        [op] if op == "resume" => {
            return scenario::checkpoint::resume(&read_input(input, MAX_BYTES)?);
        }
        [op, tick] | [op, tick, _]
            if op == "checkpoint" && (args.len() == 2 || args[2] == "--sample") =>
        {
            let tick = tick.parse().map_err(|_| Fault::new("invalid_tick"))?;
            let case = if args.len() == 3 {
                Scenario::parse(SAMPLE.as_bytes())?
            } else {
                Scenario::parse(&read_input(input, MAX_BYTES)?)?
            };
            return scenario::checkpoint::create(case, tick);
        }
        [op] | [op, _] if op == "reduce" => {
            let limit = args.get(1).map_or(Ok(MAX_ATTEMPTS), |v| {
                v.parse()
                    .ok()
                    .filter(|n| (1..=MAX_ATTEMPTS).contains(n))
                    .ok_or_else(|| Fault::new("invalid_limit"))
            })?;
            return artifact::prepare(Scenario::parse(&read_input(input, MAX_BYTES)?)?, limit);
        }
        [op, id] if op == "save" => {
            access.check("save", id)?;
            return artifact::save(id, input);
        }
        [op, id] if op == "replay" => return artifact::replay(id, false),
        [op, id, flag] if op == "replay" && flag == "--original" => {
            return artifact::replay(id, true);
        }
        _ => {}
    }
    match args.first().map(String::as_str) {
        Some("compare") if args.len() == 1 => {
            return compare::compare(&read_input(input, compare::MAX_BYTES)?);
        }
        Some("sample") if args.len() == 1 => {
            return Ok((
                0,
                json!({"sample":serde_json::from_str::<Value>(SAMPLE).unwrap()}),
            ));
        }
        Some("schema") if args.len() == 1 => {
            return Ok((
                0,
                json!({
                    "schema": serde_json::from_str::<Value>(SCHEMA).unwrap(),
                    "max_bytes": MAX_BYTES,
                    "operations": commands::operations(),
                    "project":{"version":1,"schema":"project schema","mcp":["mcp","--projects"]},
                    "session":scenario::session::description(),
                    "crossing":{"version":1,"schema":"crossing schema","sample":"crossing sample","take_version":1},
                    "frontier":{"version":1,"schema":"frontier schema","sample":"frontier sample","brief":"frontier brief","campaign":"frontier campaign schema","campaign_outline":"frontier campaign outline","campaign_compose":"frontier campaign compose","compose":"frontier compose","world":"frontier world schema"},
                    "wilds":{"version":1,"schema":"wilds schema","sample":"wilds sample"},
                    "camp":{"version":1,"schema":"camp schema","sample":"camp sample","brief":"camp brief","compose":"camp compose"},
                    "hunt":{"version":1,"schema":"hunt schema","sample":"hunt sample"},
                    "room3":{"version":1,"schema":"room3 schema","sample":"room3 sample"},
                    "audit":{"max_bytes":scenario::audit::MAX_BYTES,"schema":scenario::audit::schema()},
                    "mcp": {"protocol":mcp::VERSION, "transport":"stdio","max_bytes":mcp::MAX_FRAME, "page_bytes":mcp::PAGE_BYTES, "default_access":"read_only"},
                    "playtest": {"input":"schema","policy":playtest::POLICY,"default_steps":playtest::DEFAULT_STEPS,"max_steps":playtest::MAX_STEPS,"sample":playtest::sample()?},
                    "windup": {
                        "operations":["show","preview ACTOR TICKS","apply ID","undo ACTOR REVISION","run [VERSION]"],
                        "max_ticks":taktvale_action::MAX_WINDUP, "max_bytes":windup::MAX_BYTES, "max_records":windup::CAPACITY
                    },
                    "checkpoint": {"version":1,"state_bytes":taktvale_action::SAVE_BYTES,"max_bytes":MAX_BYTES,"resume_input":"full checkpoint response"},
                    "reduce": {"max_attempts": MAX_ATTEMPTS,"input":"schema"},
                    "artifact": {"version":1,"max_bytes":artifact::MAX_BYTES,"id":"sha256","file":"taktvale-<id>.json"},
                    "compare": {
                        "max_bytes": compare::MAX_BYTES,
                        "schema": serde_json::from_str::<Value>(compare::SCHEMA).unwrap()
                    }
                }),
            ));
        }
        _ => {}
    }
    let example = args.last().is_some_and(|s| s == "--sample");
    if example {
        args.pop();
    }
    let tick = match args.as_slice() {
        [op] if op == "run" => None,
        [op, tick] if op == "inspect" => Some(
            tick.parse::<u32>()
                .map_err(|_| Fault::new("invalid_tick"))?,
        ),
        _ => return Err(Fault::new("usage")),
    };
    let bytes;
    let data = if example {
        SAMPLE.as_bytes()
    } else {
        bytes = read_input(input, MAX_BYTES)?;
        &bytes
    };
    Scenario::parse(data)?.play(tick)
}

fn response(outcome: Result<(u8, Value), Fault>) -> (u8, Value) {
    let (code, mut result) = outcome.unwrap_or_else(|err| {
        let code = match err.code {
            "storage_write" => 1,
            "artifact_exists"
            | "artifact_mismatch"
            | "invalid_artifact_id"
            | "storage_denied"
            | "write_denied"
            | "stale_page"
            | "preview_mismatch"
            | "stale_undo"
            | "revision_conflict"
            | "history_limit" => 4,
            _ => 2,
        };
        (code, json!({"error":err}))
    });
    result["api"] = json!(1);
    result["status"] = json!(match code {
        0 => "ok",
        1 => "error",
        2 => "invalid",
        4 => "refused",
        5 => "incomplete",
        _ => "failed",
    });
    if result["error"]["code"] == "usage" {
        result["usage"] = json!(
            "taktvale mcp [--projects | --project-store DIR [--allow-project-write ID] | --allow-save ID | --allow-apply ID] | taktvale [--read-only] project (schema | check | inspect BOUNDARY | store-schema | recover DIR) | taktvale project write DIR ID | sample | schema | playtest [LIMIT] [--sample] | run [--sample] | inspect TICK [--sample] | checkpoint TICK [--sample] | resume | session [--sample] | audit | crossing (sample [hearth|frostbank|cedar] | brief | compose | schema | run [--sample] | audit [--sample | take] | survey TICK [--sample] | survey take TICK | handoff TICK [--sample] | inspect TICK [--sample] | checkpoint TICK [--sample] | resume | compare | record TICK [--sample] | extend | playback TICK | retake) | frontier (campaign (outline | compose [project] | sample | schema | check [ROUTE]) | world (schema | checkpoint [--sample] | resume [BOUNDARY]) | sample | brief | compose | schema | run [--sample] | inspect TICK [--sample] | checkpoint TICK [--sample] | explain BOUNDARY | evade BOUNDARY SLOT | profile BOUNDARY | resume | compare) | wilds (sample | schema | run [--sample] | query) | camp (sample | brief | compose | schema | run [--sample] | inspect INDEX [--sample]) | hunt (sample | schema | run [--sample] | inspect TICK [--sample] | profile [--sample]) | room3 (sample | schema | place X Y Z [FIRST_TICK] [--sample] | run [--sample] | inspect TICK [--sample] | compare) | compare | reduce [LIMIT] | save ID | replay ID [--original] | windup (show | preview ACTOR TICKS | apply ID | undo ACTOR REVISION | run [VERSION])"
        );
    }
    (code, result)
}

fn main() -> ExitCode {
    let args = std::env::args_os()
        .skip(1)
        // Retain one argument beyond the longest invocation to reject trailing input.
        .take(9)
        .map(|s| s.into_string().map_err(|_| Fault::new("usage")))
        .collect::<Result<Vec<_>, _>>();
    if let Ok(args) = &args
        && args.first().is_some_and(|s| s == "mcp")
    {
        return mcp::serve(&args[1..]);
    }
    let (code, result) = response(args.and_then(|mut args| {
        let access = if args.first().is_some_and(|arg| arg == "--read-only") {
            args.remove(0);
            Access::ReadOnly
        } else {
            Access::Direct
        };
        execute(args, io::stdin().lock(), &access)
    }));
    if writeln!(io::stdout().lock(), "{result}").is_err() {
        return ExitCode::from(1);
    }
    ExitCode::from(code)
}
