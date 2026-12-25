//! Dedicated readers accept just the v1 check and inspect operations.
use crate::{
    protocol::{self, Fault},
    replay::{self, Replay},
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    process::ExitCode,
};

fn execute<R: Replay>() -> Result<(u8, Value), Fault> {
    let args = std::env::args_os()
        .skip(1)
        .take(3)
        .map(|s| s.into_string().map_err(|_| Fault::new("usage")))
        .collect::<Result<Vec<_>, _>>()?;
    let at = replay::parse(&args)?;
    let request = replay::request(io::stdin().lock(), &["expected"])?;
    if request["game"] != R::GAME {
        return Err(Fault::new("unsupported_game"));
    }
    replay::classify::<R>(replay::run::<R>(&request, at))
}

pub(super) fn main<R: Replay>() -> ExitCode {
    let (code, mut value) = protocol::response(execute::<R>());
    if value["error"]["code"] == "usage" {
        value["usage"] = json!("check | inspect BOUNDARY");
    }
    if writeln!(io::stdout().lock(), "{value}").is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(code)
}
