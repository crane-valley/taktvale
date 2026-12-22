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
        "action":{"type":"string","enum":["wait","west","east","north","south","fell","build","tend"]}}),
    );
    order["properties"]["count"] = json!({"type":"integer","minimum":1,"maximum":128,"default":1});
    let mut plan = shape(json!({
        "version":{"const":1},"world":{"type":"integer","minimum":1,"maximum":u64::MAX},
        "ticks":integer(1,MAX_TICKS.into()),"origin":shape(json!({"x":tile,"z":tile})),
        "extent":fixed(integer(1,8),2),"players":fixed(point.clone(),4),"start":point,"goal":point,
        "budget":budget,"tree":solid,"log":solid,"shelter":solid,
        "timber":integer(1,u16::MAX.into()),"cost":integer(1,u16::MAX.into()),
        "orders":{"type":"array","maxItems":MAX_ORDERS,"items":order}
    }));
    let mut rules = shape(json!({
        "hearth":point,"radius":integer(1,MAX_RADIUS),
        "cold_from":integer(0,(MAX_TICKS-1).into()),"pulse_ticks":integer(1,MAX_TICKS.into()),
        "fuel_ticks":integer(1,MAX_TICKS.into()),"warmth_max":integer(1,u8::MAX.into())
    }));
    rules["description"] = json!(
        "Optional campfire. The tend action requires survival rules. Use a clear floor point, a radius in world units and a cold_from tick before the end."
    );
    plan["properties"]["survival"] = rules;
    plan
}

pub fn save_schema() -> Value {
    shape(
        json!({"crossing":schema(),"checkpoint":{"type":"object","description":"Return the checkpoint unchanged."}}),
    )
}

pub fn take_schema() -> Value {
    let actions = json!({"enum":["wait","west","east","north","south","fell","build","tend"]});
    shape(json!({"version":{"const":1},"crossing":schema(),
        "inputs":{"type":"array","maxItems":MAX_TICKS,"items":fixed(actions,4)},
        "checkpoint":{"type":"object","description":"Use the complete verified checkpoint."}}))
}

pub fn extension_schema() -> Value {
    let action = json!({"enum":[null,"wait","west","east","north","south","fell","build","tend"]});
    shape(
        json!({"take":take_schema(),"steps":{"type":"array","minItems":1,
        "maxItems":MAX_EXTENSION,"items":fixed(action,4)}}),
    )
}

pub fn retake_schema() -> Value {
    shape(json!({"take":take_schema(),"crossing":schema()}))
}

fn exported(live: &Live<'_>) -> Result<Value, Fault> {
    let err = |_: std::io::Error| Fault::new("crossing_replay");
    Ok(
        json!({"version":1,"take":live.capture().map_err(err)?,"replay":live.summary().map_err(err)?}),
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
            "take_schema":take_schema(),"max_take_bytes":MAX_TAKE_BYTES,"max_edit_bytes":MAX_EDIT_BYTES,"max_extension":MAX_EXTENSION,
            "max_bytes":MAX_BYTES,"max_save_bytes":MAX_TRANSFER,"max_pair_bytes":MAX_PAIR_BYTES,
            "hz":60,"units_per_metre":METRE,"tile_size":TILE_SIZE,"travel_per_tick":MAX_GROUNDED_TRAVEL}),
            ));
        }
        [op, variant] if op == "sample" && variant == "hearth" && !sample => {
            return Ok((
                0,
                json!({"crossing":serde_json::from_str::<Value>(HEARTH).unwrap()}),
            ));
        }
        [op] if op == "sample" && !sample => {
            return Ok((
                0,
                json!({"crossing":serde_json::from_str::<Value>(SAMPLE).unwrap()}),
            ));
        }
        [op] if op == "extend" && !sample => {
            let data = crate::read_input(input, MAX_EDIT_BYTES as u64)?;
            let (take, steps) =
                Take::extension(&data).map_err(|_| Fault::new("invalid_crossing_extension"))?;
            let err = |_: std::io::Error| Fault::new("crossing_replay");
            let mut play = take.resume().map_err(err)?;
            for overrides in steps {
                play.control(overrides).map_err(err)?;
            }
            return Ok((0, exported(&play)?));
        }
        [op] if op == "retake" && !sample => {
            let data = crate::read_input(input, MAX_EDIT_BYTES as u64)?;
            let (take, mission) =
                Take::edit(&data).map_err(|_| Fault::new("invalid_crossing_edit"))?;
            let (play, comparison) = take
                .retake(&mission)
                .map_err(|_| Fault::new("invalid_crossing_retake"))?;
            let mut result = exported(&play)?;
            result["comparison"] = comparison;
            return Ok((0, result));
        }
        [op, t] if op == "playback" && !sample => {
            let tick: u32 = t.parse().map_err(|_| Fault::new("invalid_tick"))?;
            let bytes = crate::read_input(input, MAX_TAKE_BYTES as u64)?;
            let take = Take::read(&bytes).map_err(|_| Fault::new("invalid_crossing_take"))?;
            let mut play = take.at(tick).map_err(|_| Fault::new("invalid_tick"))?;
            let err = |_: std::io::Error| Fault::new("crossing_replay");
            let frame = play.view().map_err(err)?;
            let replay = play.summary().map_err(err)?;
            let next = take
                .inputs()
                .get(tick as usize)
                .map(|&row| play.step(row))
                .transpose()
                .map_err(err)?;
            return Ok((
                0,
                json!({"version":1,"recorded":take.ticks(),"view":frame,"replay":replay,"next":next}),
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
        [op, t] if matches!(op.as_str(), "inspect" | "checkpoint" | "record") => Some((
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
    if let Some(("record", boundary)) = at {
        if boundary > mission.ticks() {
            return Err(Fault::new("invalid_tick"));
        }
        let mut live = Live::new(&mission).map_err(replay_error)?;
        live.guide_to(boundary).map_err(replay_error)?;
        return Ok((0, exported(&live)?));
    }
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
