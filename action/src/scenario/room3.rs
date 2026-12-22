use super::{Fault, decode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use taktvale_action::{
    room3::{
        Events, MAX_BEACONS, MAX_BYTES, MAX_LEGS, MAX_TICKS, Reject, Room, SAMPLE, Scene, State,
    },
    space3::{Axis, Input, LIMIT, LocalTick, MAX_BOXES, Position, TickSpan, WorldTick},
};

pub fn coordinate() -> Value {
    json!({"type":"integer","minimum":-LIMIT,"maximum":LIMIT-1})
}

pub fn schema() -> Value {
    let component = coordinate();
    let point = json!({"type":"array","minItems":3,"maxItems":3,"items":component});
    let direction = json!({"type":"integer","minimum":-1,"maximum":1});
    json!({"type":"object","additionalProperties":false,
    "required":["format","rules","content","spawn","return_y","solids","beacons","route"],
    "properties":{
        "format":{"const":1},"rules":{"const":1},"content":{"const":1},
        "spawn":point,"return_y":component,
        "solids":{"type":"array","minItems":1,"maxItems":MAX_BOXES,"items":{
            "type":"object","additionalProperties":false,"required":["id","min","max"],
            "properties":{"id":{"type":"integer","minimum":1,"maximum":u32::MAX},"min":point,"max":point}}},
        "beacons":{"type":"array","minItems":1,"maxItems":MAX_BEACONS,"items":{
            "type":"object","additionalProperties":false,"required":["id","at"],
            "properties":{"id":{"type":"integer","minimum":1,"maximum":MAX_BEACONS},"at":point}}},
        "route":{"type":"array","minItems":1,"maxItems":MAX_LEGS,"items":{
            "type":"object","additionalProperties":false,"required":["ticks","x","z","jump"],
            "properties":{"ticks":{"type":"integer","minimum":1,"maximum":MAX_TICKS},"x":direction,"z":direction,"jump":{"type":"boolean"}}}}
    }})
}

pub fn description() -> Value {
    json!({"version":1,"schema":schema(),"max_ticks":MAX_TICKS,"max_bytes":MAX_BYTES,"pair_max_bytes":2*MAX_BYTES,
        "metre":4096,"frequency":60,"sample":"room3 sample","operations":["sample","schema","place","run","inspect","compare"]})
}

pub fn sample() -> Value {
    json!({"scene":serde_json::from_str::<Value>(SAMPLE).unwrap()})
}

fn fault(e: Reject) -> Fault {
    Fault::new(e.code())
}

#[derive(Serialize)]
struct Frame {
    tick: u32,
    input: Input,
    before: State,
    after: State,
    events: Events,
}

fn next(room: &Room, state: &mut State, input: Input) -> Result<Frame, Fault> {
    let before = *state;
    let (after, events) = room.step(before, input).map_err(|e| Fault {
        tick: Some(before.tick),
        ..fault(e)
    })?;
    *state = after;
    Ok(Frame {
        tick: before.tick,
        input,
        before,
        after,
        events,
    })
}

pub fn destination(coords: [&str; 3]) -> Result<Position, Fault> {
    let mut point = [0; 3];
    for ((out, s), name) in point.iter_mut().zip(coords).zip(["x", "y", "z"]) {
        *out = s
            .parse()
            .map_err(|_| Fault::at("invalid_coordinate", name))?;
    }
    Position::new(point).map_err(|e| fault(e.into()))
}

pub fn first_tick(s: &str) -> Result<WorldTick, Fault> {
    s.parse::<u64>()
        .ok()
        .filter(|t| t.to_string() == s)
        .map(WorldTick)
        .ok_or_else(|| Fault::at("invalid_world_tick", "first_tick"))
}

pub fn place(bytes: &[u8], spawn: Position, start: WorldTick) -> Result<(u8, Value), Fault> {
    let source = Room::read(bytes).map_err(fault)?;
    let room = source.relocated(spawn).map_err(fault)?;
    let span = TickSpan::new(start, LocalTick(0)..LocalTick(room.inputs().len() as u32))
        .ok_or_else(|| fault(Reject::Exhausted))?;
    // A valid static layout can still send the player outside the world.
    let (_, result, end) = replay(&room, None)?;
    let scene = room.scene();
    if serde_json::to_vec(scene).unwrap().len() > MAX_BYTES {
        return Err(Fault::new("placed_scene_limit"));
    }
    let delta = spawn.delta_from(source.initial().body.feet());
    Ok((
        0,
        json!({
            "version":1, "scene":scene, "source_layout":source.layout_id(),
            "world":{
                "first_tick":start.0.to_string(), "end_tick":span.end_world().0.to_string(),
                "translation_units":delta.0, "final_feet":end.body.feet().world(),
            },
            "run":result
        }),
    ))
}

pub fn run(bytes: &[u8], inspect: Option<u32>) -> Result<(u8, Value), Fault> {
    let room = Room::read(bytes).map_err(fault)?;
    let (code, result, _) = replay(&room, inspect)?;
    Ok((code, result))
}

fn replay(room: &Room, inspect: Option<u32>) -> Result<(u8, Value, State), Fault> {
    if inspect.is_some_and(|t| t as usize >= room.inputs().len()) {
        return Err(Fault::new("invalid_tick"));
    }
    let mut state = room.initial();
    let mut digest = Sha256::new();
    digest.update(serde_json::to_vec(&state).unwrap());
    let mut first_wall = None;
    let mut first_step = None;
    let mut pickups = vec![];
    let mut returns = 0;
    for &input in room.inputs() {
        let frame = next(room, &mut state, input)?;
        let e = &frame.events;
        if inspect == Some(frame.tick) {
            let colliders: Vec<_> = room
                .space()
                .solids()
                .iter()
                .filter(|s| e.contacts.iter().any(|c| c.solid == s.id))
                .collect();
            return Ok((
                0,
                json!({"version":1,"layout":room.layout_id(),"frame":frame,"solids":colliders}),
                state,
            ));
        }
        for c in &e.contacts {
            if c.step_up != 0 {
                first_step.get_or_insert(frame.tick);
            } else if c.axis != Axis::Y {
                first_wall.get_or_insert(frame.tick);
            }
        }
        for &id in &e.collected {
            pickups.push(json!({"id":id,"tick":frame.tick}));
        }
        returns += u32::from(e.returned);
        digest.update(serde_json::to_vec(&(input, state, e)).unwrap());
    }
    let complete = room.complete(state);
    Ok((
        if complete { 0 } else { 3 },
        json!({"version":1,"layout":room.layout_id(),"complete":complete,
        "trajectory":format!("{:x}",digest.finalize()),"state":state,"pickups":pickups,
        "returns":returns,"first_wall":first_wall,"first_step":first_step}),
        state,
    ))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    expected: Scene,
    observed: Scene,
}

fn difference<T: PartialEq + Serialize>(tick: u32, a: T, b: T) -> Option<Value> {
    (a != b).then(|| json!({"tick":tick,"expected":a,"observed":b}))
}

pub fn compare(bytes: &[u8]) -> Result<(u8, Value), Fault> {
    let pair: Pair = decode(bytes, "invalid_scene_pair")?;
    let a = Room::new(pair.expected).map_err(|e| Fault::at(e.code(), "expected"))?;
    let b = Room::new(pair.observed).map_err(|e| Fault::at(e.code(), "observed"))?;
    let (mut sa, mut sb) = (a.initial(), b.initial());
    let mut states = difference(0, sa, sb);
    let mut inputs = None;
    let mut events = None;
    for t in 0..a.inputs().len().max(b.inputs().len()) {
        let tick = t as u32;
        let (x, y) = (a.inputs().get(t), b.inputs().get(t));
        inputs = inputs.or_else(|| difference(tick, x, y));
        let ax = x.map(|&i| next(&a, &mut sa, i)).transpose()?;
        let by = y.map(|&i| next(&b, &mut sb, i)).transpose()?;
        states = states.or_else(|| {
            difference(
                tick + 1,
                ax.as_ref().map(|f| f.after),
                by.as_ref().map(|f| f.after),
            )
        });
        events = events.or_else(|| {
            difference(
                tick,
                ax.as_ref().map(|f| &f.events),
                by.as_ref().map(|f| &f.events),
            )
        });
    }
    let layouts = [a.layout_id(), b.layout_id()];
    let identical =
        layouts[0] == layouts[1] && inputs.is_none() && states.is_none() && events.is_none();
    Ok((
        if identical { 0 } else { 3 },
        json!({"version":1,"layouts":layouts,"identical":identical,
        "first":{"input":inputs,"state":states,"events":events}}),
    ))
}
