//! File-free crossing operations shared by the CLI and MCP.
use super::Fault;
use serde_json::{Value, json};
use std::io::Read;
use taktvale_action::{
    crossing::*,
    navigation::{MAX_EXPANSIONS_PER_TICK, MAX_SEARCH_NODES, TILE_SIZE},
    space3::{LIMIT, MAX_GROUNDED_TRAVEL, METRE},
};

fn integer(lo: i64, hi: i64) -> Value {
    json!({"type":"integer","minimum":lo,"maximum":hi})
}
fn fixed(item: Value, n: usize) -> Value {
    json!({"type":"array","items":item,"minItems":n,"maxItems":n})
}
fn shape(properties: Value) -> Value {
    let keys = properties.as_object().unwrap().keys().collect::<Vec<_>>();
    json!({"type":"object","properties":properties,"required":keys,"additionalProperties":false})
}

pub fn schema() -> Value {
    let point = fixed(integer(-LIMIT, LIMIT - 1), 3);
    let tile = integer(-LIMIT / TILE_SIZE, LIMIT / TILE_SIZE - 2);
    let solid = shape(json!({"id":integer(2,u32::MAX.into()),"min":point,"max":point}));
    let nodes = integer(1, MAX_SEARCH_NODES.into());
    let budget = shape(
        json!({"per_tick":integer(1,MAX_EXPANSIONS_PER_TICK.into()),"expansions":nodes,"discovered":nodes,"frontier":nodes}),
    );
    let mut order = shape(
        json!({"tick":integer(0,(MAX_TICKS-1).into()),"seat":integer(1,4),
        "action":{"type":"string","enum":["wait","west","east","north","south","fell","build"]}}),
    );
    order["properties"]["count"] = json!({"type":"integer","minimum":1,"maximum":128,"default":1});
    shape(json!({
        "version":{"const":1},"world":{"type":"integer","minimum":1,"maximum":u64::MAX},
        "ticks":integer(1,MAX_TICKS.into()),"origin":shape(json!({"x":tile,"z":tile})),
        "extent":fixed(integer(1,8),2),"players":fixed(point.clone(),4),"start":point,"goal":point,
        "budget":budget,"tree":solid,"log":solid,"shelter":solid,
        "timber":integer(1,u16::MAX.into()),"cost":integer(1,u16::MAX.into()),
        "orders":{"type":"array","maxItems":MAX_ORDERS,"items":order}
    }))
}

pub fn save_schema() -> Value {
    shape(
        json!({"crossing":schema(),"checkpoint":{"type":"object","description":"Return the checkpoint unchanged."}}),
    )
}

fn report(value: Value) -> (u8, Value) {
    (if value["success"] == true { 0 } else { 5 }, value)
}
pub fn execute(mut args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    let sample = args.last().is_some_and(|s| s == "--sample");
    if sample {
        args.pop();
    }
    let at = match &args[1..] {
        [op] if op == "schema" && !sample => {
            return Ok((
                0,
                json!({"version":1,"schema":schema(),"save_schema":save_schema(),
            "max_bytes":MAX_BYTES,"max_save_bytes":MAX_TRANSFER,"max_pair_bytes":MAX_PAIR_BYTES,
            "hz":60,"units_per_metre":METRE,"tile_size":TILE_SIZE,"travel_per_tick":MAX_GROUNDED_TRAVEL}),
            ));
        }
        [op] if op == "sample" && !sample => {
            return Ok((
                0,
                json!({"crossing":serde_json::from_str::<Value>(SAMPLE).unwrap()}),
            ));
        }
        [op] if op == "compare" && !sample => {
            let pair = crate::read_input(input, MAX_PAIR_BYTES as u64)?;
            let (a, b) = Mission::pair(&pair).map_err(|_| Fault::new("invalid_crossing_pair"))?;
            let delta = compare(&a, &b).map_err(|_| Fault::new("crossing_replay"))?;
            let same = delta["same_plan"] == true && delta["same_replay"] == true;
            return Ok((if same { 0 } else { 3 }, delta));
        }
        [op] if op == "resume" && !sample => {
            let bytes = crate::read_input(input, MAX_TRANSFER as u64)?;
            return resume(&bytes)
                .map(report)
                .map_err(|_| Fault::new("invalid_crossing_save"));
        }
        [op] if op == "run" => None,
        [op, t] if op == "inspect" || op == "checkpoint" => Some((
            op.as_str(),
            t.parse::<u32>().map_err(|_| Fault::new("invalid_tick"))?,
        )),
        _ => return Err(Fault::new("usage")),
    };
    let bytes = if sample {
        SAMPLE.as_bytes().to_vec()
    } else {
        crate::read_input(input, MAX_BYTES as u64)?
    };
    let mission = Mission::read(&bytes).map_err(|_| Fault::new("invalid_crossing"))?;
    let replay_error = |_: std::io::Error| Fault::new("crossing_replay");
    let mut record = Record::new(&mission).map_err(replay_error)?;
    if let Some((op, tick)) = at {
        if tick > mission.ticks() || (op == "inspect" && tick == mission.ticks()) {
            return Err(Fault::new("invalid_tick"));
        }
        record.advance_to(tick).map_err(replay_error)?;
        if op == "checkpoint" {
            return Ok((0, json!({"save":record.transfer()})));
        }
        let before = record.state();
        let turn = record.advance().map_err(replay_error)?;
        return Ok((0, json!({"version":1,"before":before,"turn":turn})));
    }
    record.advance_to(mission.ticks()).map_err(replay_error)?;
    Ok(report(record.summary()))
}
