//! File-free crossing operations shared by the CLI and MCP.
use super::Fault;
use serde_json::{Value, json};
use std::io::Read;
pub use taktvale_action::crossing::schema::{
    brief_schema, extension_schema, handoff_schema, retake_schema, save_schema, schema, take_schema,
};
use taktvale_action::{
    crossing::*,
    navigation::TILE_SIZE,
    space3::{MAX_GROUNDED_TRAVEL, METRE},
};

fn exported(live: &Live<'_>) -> Result<Value, Fault> {
    let err = |_: std::io::Error| Fault::new("crossing_replay");
    Ok(
        json!({"version":1,"take":live.capture().map_err(err)?,"replay":live.summary().map_err(err)?}),
    )
}

fn report(value: Value) -> (u8, Value) {
    (if value["success"] == true { 0 } else { 5 }, value)
}
fn surveyed(survey: std::io::Result<survey::Survey>) -> Result<(u8, Value), Fault> {
    survey
        .and_then(survey::Survey::into_report)
        .map(|report| (0, report))
        .map_err(|_| Fault::new("crossing_replay"))
}

pub fn execute(mut args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    let sample = args.last().is_some_and(|s| s == "--sample");
    if sample {
        args.pop();
    }
    let at = match &args[1..] {
        [op] if op == "brief" && !sample => {
            let example = compose::example().map_err(|_| Fault::new("crossing_brief"))?;
            return Ok((
                0,
                json!({"crossing_brief":example,"brief_schema":brief_schema(),"max_brief_bytes":compose::MAX_BRIEF}),
            ));
        }
        [op] if op == "compose" && !sample => {
            let bytes = crate::read_input(input, compose::MAX_BRIEF as u64)?;
            return compose::compile(&bytes)
                .map(report)
                .map_err(|_| Fault::new("invalid_crossing_brief"));
        }
        [op, t] if op == "handoff" => {
            let tick: u32 = t.parse().map_err(|_| Fault::new("invalid_tick"))?;
            let trial = if sample {
                ownership::Trial::read(CEDAR.as_bytes(), ownership::PLACEMENT)
            } else {
                let data = crate::read_input(input, ownership::MAX_HANDOFF as u64)?;
                ownership::Trial::read_handoff(&data)
            }
            .map_err(|_| Fault::new("invalid_crossing_handoff"))?;
            if tick >= trial.available() {
                return Err(Fault::new("invalid_tick"));
            }
            let report = trial
                .handoff(tick)
                .map_err(|_| Fault::new("crossing_replay"))?;
            return Ok((0, json!(report)));
        }
        [op] if op == "schema" && !sample => {
            return Ok((
                0,
                json!({"version":1,"schema":schema(),"save_schema":save_schema(),
            "placement_schema":taktvale_action::crossing::schema::placement_schema(),
            "handoff_fields":{"placement":"placement_schema","recording":["schema","take_schema"]},
            "max_handoff_bytes":ownership::MAX_HANDOFF,
            "placement":serde_json::from_slice::<Value>(ownership::PLACEMENT).unwrap(),
            "take_schema":take_schema(),"max_take_bytes":MAX_TAKE_BYTES,"max_edit_bytes":MAX_EDIT_BYTES,"max_extension":MAX_EXTENSION,
            "max_bytes":MAX_BYTES,"max_save_bytes":MAX_TRANSFER,"max_pair_bytes":MAX_PAIR_BYTES,
            "hz":60,"units_per_metre":METRE,"tile_size":TILE_SIZE,"travel_per_tick":MAX_GROUNDED_TRAVEL,"carry_limit":CARRY_LIMIT}),
            ));
        }
        [op, variant] if op == "sample" && !sample => {
            let doc = match variant.as_str() {
                "hearth" => HEARTH,
                "frostbank" => FROSTBANK,
                "cedar" => CEDAR,
                _ => return Err(Fault::new("usage")),
            };
            return Ok((
                0,
                json!({"crossing":serde_json::from_str::<Value>(doc).unwrap()}),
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
        [op, kind, t] if op == "survey" && kind == "take" && !sample => {
            let tick: u32 = t.parse().map_err(|_| Fault::new("invalid_tick"))?;
            let bytes = crate::read_input(input, MAX_TAKE_BYTES as u64)?;
            let take = Take::read(&bytes).map_err(|_| Fault::new("invalid_crossing_take"))?;
            if tick > take.ticks() {
                return Err(Fault::new("invalid_tick"));
            }
            return surveyed(take.survey(tick));
        }
        [op, kind] if op == "audit" && kind == "take" && !sample => {
            let bytes = crate::read_input(input, MAX_TAKE_BYTES as u64)?;
            let take = Take::read(&bytes).map_err(|_| Fault::new("invalid_crossing_take"))?;
            return take
                .audit()
                .map(report)
                .map_err(|_| Fault::new("crossing_replay"));
        }
        [op] if matches!(op.as_str(), "run" | "audit") => None,
        [op, t] if matches!(op.as_str(), "inspect" | "checkpoint" | "record" | "survey") => Some((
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
    if args[1] == "audit" {
        return mission.audit().map(report).map_err(replay_error);
    }
    if let Some((op @ ("record" | "survey"), boundary)) = at {
        if boundary > mission.ticks() {
            return Err(Fault::new("invalid_tick"));
        }
        if op == "survey" {
            return surveyed(mission.survey(boundary));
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
