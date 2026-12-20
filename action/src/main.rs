mod compare;
mod scenario;

use scenario::{Fault, Scenario};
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
                    "operations": ["sample", "schema", "run", "inspect", "compare"],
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
        .take(4)
        .map(|s| s.into_string().map_err(|_| Fault::new("usage")))
        .collect::<Result<Vec<_>, _>>();
    let (code, mut result) = args
        .and_then(|args| execute(args, io::stdin().lock()))
        .unwrap_or_else(|err| (2, json!({"error":err})));
    result["api"] = json!(1);
    result["status"] = json!(match code {
        0 => "ok",
        2 => "invalid",
        _ => "failed",
    });
    if result["error"]["code"] == "usage" {
        result["usage"] =
            json!("taktvale sample | schema | run [--sample] | inspect TICK [--sample] | compare");
    }
    if writeln!(io::stdout().lock(), "{result}").is_err() {
        return ExitCode::from(1);
    }
    ExitCode::from(code)
}
