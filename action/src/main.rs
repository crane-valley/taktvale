mod artifact;
mod compare;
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

fn execute(mut args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    if args.first().is_some_and(|op| op == "windup") {
        return windup::execute(&args[1..], input);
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
        [op] | [op, _] if op == "reduce" => {
            let limit = args.get(1).map_or(Ok(MAX_ATTEMPTS), |v| {
                v.parse()
                    .ok()
                    .filter(|n| (1..=MAX_ATTEMPTS).contains(n))
                    .ok_or_else(|| Fault::new("invalid_limit"))
            })?;
            return artifact::prepare(Scenario::parse(&read_input(input, MAX_BYTES)?)?, limit);
        }
        [op, id] if op == "save" => return artifact::save(id, input),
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
                    "operations": ["sample", "schema", "run", "inspect", "compare", "reduce", "save", "replay", "windup", "playtest"],
                    "playtest": {"input":"schema","policy":playtest::POLICY,"default_steps":playtest::DEFAULT_STEPS,"max_steps":playtest::MAX_STEPS,"sample":playtest::sample()?},
                    "windup": {
                        "operations":["show","preview ACTOR TICKS","apply ID","undo ACTOR REVISION","run [VERSION]"],
                        "max_ticks":taktvale_action::MAX_WINDUP, "max_bytes":windup::MAX_BYTES, "max_records":windup::CAPACITY
                    },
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

fn main() -> ExitCode {
    let args = std::env::args_os()
        .skip(1)
        .take(5)
        .map(|s| s.into_string().map_err(|_| Fault::new("usage")))
        .collect::<Result<Vec<_>, _>>();
    let (code, mut result) = args
        .and_then(|args| execute(args, io::stdin().lock()))
        .unwrap_or_else(|err| {
            let code = match err.code {
                "storage_write" => 1,
                "artifact_exists"
                | "artifact_mismatch"
                | "invalid_artifact_id"
                | "storage_denied"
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
            "taktvale sample | schema | playtest [LIMIT] [--sample] | run [--sample] | inspect TICK [--sample] | compare | reduce [LIMIT] | save ID | replay ID [--original] | windup (show | preview ACTOR TICKS | apply ID | undo ACTOR REVISION | run [VERSION])"
        );
    }
    if writeln!(io::stdout().lock(), "{result}").is_err() {
        return ExitCode::from(1);
    }
    ExitCode::from(code)
}
