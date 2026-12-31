mod schema;
mod store;

use super::Fault;
pub(crate) use schema::{request_schema, store_schema};
use serde_json::{Value, json};
use std::io::Read;
use taktvale_expedition::{frontier, replay::Expedition};
use taktvale_replay::{MAX_BYTES, Replay, Run, classify, parse, run};
use taktvale_settlement::{self as camp, replay::Settlement};

pub(crate) const MAX_BOUNDARY: u32 = frontier::MAX_TICKS;
const _: () = assert!(MAX_BYTES == 2 * frontier::world::MAX_WORLD_SAVE + 4096);

enum Operation<'a> {
    Replay(Option<u32>),
    Store(store::Operation<'a>),
}

impl Operation<'_> {
    fn execute<R: store::Source>(self, request: &Value) -> Result<(u8, Value), Fault> {
        classify::<R>(match self {
            Self::Replay(at) => run::<R>(request, at),
            Self::Store(operation) => operation.execute::<R>(request),
        })
    }
}

pub fn execute(
    args: &[String],
    input: impl Read,
    access: &crate::Access,
) -> Result<(u8, Value), Fault> {
    let operation = match args {
        [op] if op == "store-schema" => return Ok((0, schema::describe_store())),
        [op, ..] if matches!(op.as_str(), "recover" | "write") => {
            Operation::Store(store::Operation::parse(args, access)?)
        }
        [op] if op == "schema" => return Ok((0, schema::describe())),
        [op, game] if op == "source" => {
            let (kind, bytes, sample) = match game.as_str() {
                "emberford" => ("mission", frontier::SAMPLE, true),
                "alder-reach" => ("brief", camp::brief::EXAMPLE, false),
                _ => return Err(Fault::at("unsupported_game", "game")),
            };
            let source: Value = serde_json::from_str(bytes).expect("embedded editor source");
            return Ok((
                0,
                json!({"version":1,"sample_matches_source":sample,
                "request":{"version":1,"game":game,"observed":{(kind):source}}}),
            ));
        }
        _ => Operation::Replay(parse(args)?),
    };
    let extra: &[&str] = match &operation {
        Operation::Replay(_) => &["expected", "expect"],
        Operation::Store(_) => &["from", "through"],
    };
    let request = taktvale_replay::request(input, extra)?;
    match request["game"].as_str() {
        Some("emberford") => operation.execute::<Expedition>(&request),
        Some("alder-reach") => operation.execute::<Settlement>(&request),
        _ => Err(Fault::new("unsupported_game")),
    }
}
