//! Dedicated readers accept just the v1 check and inspect operations.
use crate::{
    protocol::{self, Fault},
    replay::{self, Replay},
};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    process::ExitCode,
};

fn execute<R: Replay>(args: &[String], input: impl Read) -> Result<(u8, Value), Fault> {
    let at = replay::parse(args)?;
    let request = replay::request(input, &["expected", "expect"])?;
    if request["game"] != R::GAME {
        return Err(Fault::new("unsupported_game"));
    }
    replay::classify::<R>(replay::run::<R>(&request, at))
}

/// Accept `["check"]` or `["inspect", "N"]` and one complete v1 JSON request.
/// Returns the process exit code and the same response as the dedicated CLI.
pub fn evaluate<R: Replay>(args: &[String], input: impl Read) -> (u8, Value) {
    response(execute::<R>(args, input))
}

fn response(outcome: Result<(u8, Value), Fault>) -> (u8, Value) {
    let (code, mut value) = protocol::response(outcome);
    if value["error"]["code"] == "usage" {
        value["usage"] = json!("check | inspect BOUNDARY");
    }
    (code, value)
}

/// Read one request from stdin and write one JSON response to stdout.
pub fn main<R: Replay>() -> ExitCode {
    let args = std::env::args_os()
        .skip(1)
        .take(3)
        .map(|s| s.into_string().map_err(|_| Fault::new("usage")))
        .collect::<Result<Vec<_>, _>>();
    let (code, value) = match args {
        Ok(args) => evaluate::<R>(&args, io::stdin().lock()),
        Err(error) => response(Err(error)),
    };
    if writeln!(io::stdout().lock(), "{value}").is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(code)
}
