//! Read-only world checkpoint operations shared by the CLI and MCP.
use super::{Fault, Read, Value, exit, integer, json, list, save_schema, shape};
use taktvale_action::{
    frontier::{
        Journal, MAX_TICKS, Mission, SAMPLE,
        world::{MAX_WORLD_SAVE, WorldJournal, WorldSave},
    },
    space3::{Position, REGION, WorldAnchor, WorldTick},
};

fn anchor_schema() -> Value {
    let axis = integer(i64::from(i32::MIN), i64::from(i32::MAX));
    shape(json!({"region":list(axis, 3, 3), "local":list(integer(0, REGION-1), 3, 3)}))
}

fn decimal() -> Value {
    json!({"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$","maxLength":20,
        "description":"Unsigned decimal integer up to 18446744073709551615."})
}

pub fn placement_schema() -> Value {
    shape(json!({"anchor":anchor_schema(),"first_tick":decimal(),"expedition":save_schema()}))
}

pub fn world_save_schema() -> Value {
    let interval = shape(json!({
        "clock":{"enum":["wildlife","encounter"]},
        "first_world":decimal(),"first_local":integer(0,i64::from(MAX_TICKS)-1),
        "end_local":integer(1,i64::from(MAX_TICKS))
    }));
    shape(json!({
        "version":{"const":1},"anchor":anchor_schema(),"first_tick":decimal(),"world_tick":decimal(),
        "spans":list(interval,0,3),"expedition":save_schema(),
        "digest":{"type":"string","pattern":"^[a-f0-9]{64}$"}
    }))
}

fn sample() -> Result<WorldJournal, &'static str> {
    let origin = Position::from_parts(
        [-2_000_000_000, 0, 2_000_000_000],
        [REGION as u32 - 1, 0, 1],
    )
    .map_err(|_| "invalid_anchor")?;
    WorldJournal::new(
        Journal::new(Mission::read(SAMPLE.as_bytes())?)?,
        WorldAnchor::new(origin),
        WorldTick((1_u64 << 53) - 2),
    )
}

fn report(world: &WorldJournal) -> Result<Value, Fault> {
    let game = world.game();
    let mut report = game.report();
    report["world_save"] = json!(world.save().map_err(Fault::new)?);
    report["valley_positions"] = json!(world.valley_positions().map_err(Fault::new)?);
    report["clocks"] =
        json!({"wildlife":game.wildlife().tick(),"encounter":game.hunt().state().tick});
    Ok(report)
}

pub fn request(args: &[String], input: impl Read) -> Result<(u8, Value), Fault> {
    let read = || crate::read_input(input, MAX_WORLD_SAVE as u64);
    match args {
        [op] if op == "schema" => Ok((
            0,
            json!({
                "version":1, "placement_schema":placement_schema(), "world_save_schema":world_save_schema(),
                "max_bytes":MAX_WORLD_SAVE, "units_per_metre":4096, "hz":60
            }),
        )),
        [op] if op == "checkpoint" => {
            let world = WorldJournal::place(&read()?).map_err(Fault::new)?;
            Ok((0, report(&world)?))
        }
        [op, flag] if op == "checkpoint" && flag == "--sample" => {
            Ok((0, report(&sample().map_err(Fault::new)?)?))
        }
        [op, rest @ ..] if op == "handoff" && rest.len() <= 1 => {
            let saved = WorldSave::read(&read()?).map_err(Fault::new)?;
            let boundary = rest
                .first()
                .map(|s| s.parse::<u32>().map_err(|_| Fault::new("invalid_boundary")))
                .transpose()?
                .unwrap_or(saved.expedition().tick);
            Ok((0, json!(saved.handoff(boundary).map_err(Fault::new)?)))
        }
        [op, rest @ ..] if op == "resume" && rest.len() <= 1 => {
            let target = rest
                .first()
                .map(|s| s.parse::<u32>().map_err(|_| Fault::new("invalid_boundary")))
                .transpose()?;
            let mut world = WorldSave::read(&read()?)
                .and_then(|save| save.verify())
                .map_err(Fault::new)?;
            let start = world.game().state().tick;
            if target.is_some_and(|t| t < start || t > world.game().mission().ticks) {
                return Err(Fault::new("invalid_boundary"));
            }
            while !world.game().finished() && Some(world.game().state().tick) != target {
                world.step(world.game().scripted()).map_err(Fault::new)?;
            }
            if target.is_some_and(|t| t != world.game().state().tick) {
                return Err(Fault::new("expedition_ended"));
            }
            let mut result = report(&world)?;
            result["restored"] = json!(start);
            Ok((
                if target.is_some() {
                    0
                } else {
                    exit(world.game())
                },
                result,
            ))
        }
        _ => Err(Fault::new("usage")),
    }
}
