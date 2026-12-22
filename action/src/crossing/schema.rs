//! Machine-readable input shapes shared by the action tools and native kit.
use super::{Action, MAX_EXTENSION, MAX_ORDERS, MAX_RADIUS, MAX_TICKS};
use crate::{
    navigation::{MAX_EXPANSIONS_PER_TICK, MAX_SEARCH_NODES, TILE_SIZE},
    space3::LIMIT,
};
use serde_json::{Value, json};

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
        "action":{"type":"string","enum":Action::ALL}}),
    );
    order["properties"]["count"] =
        json!({"type":"integer","minimum":1,"maximum":super::plan::MAX_RUN,"default":1});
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
    let mut hauling = shape(json!({"depot":point}));
    hauling["description"] = json!(
        "Optional timber hauling. Use haul once by the fallen log to load up to four units and again by the depot to deliver them. Place the depot on clear ground."
    );
    plan["properties"]["hauling"] = hauling;
    plan
}

pub fn brief_schema() -> Value {
    let work = shape(json!({"seat":integer(1,4),
        "job":{"type":"string","enum":["fell","pickup","deposit","build","tend","warm"]}}));
    let mut movement = shape(json!({"seat":integer(1,4),"job":{"const":"move"},
        "xz":fixed(integer(-LIMIT,LIMIT-1),2)}));
    movement["properties"]["radius"] = json!({"type":"integer","minimum":0,
        "maximum":MAX_RADIUS,"default":crate::space3::MAX_GROUNDED_TRAVEL});
    let mut stage = shape(json!({
        "name":{"type":"string","minLength":1,"maxLength":64},
        "tasks":{"type":"array","minItems":1,"maxItems":4,"items":{"oneOf":[movement,work]},
            "description":"One task per seat. Walk to targets automatically. Warm gathers within the heat radius. Tend waits for an existing fire to go out."}
    }));
    stage["properties"]["start"] = integer(0, (MAX_TICKS - 1).into());
    let mut plan = schema();
    plan["description"] = json!("Base plan. Compilation replaces its orders in the result only.");
    shape(json!({"version":{"const":1},"crossing":plan,
        "stages":{"type":"array","minItems":1,"maxItems":super::compose::MAX_STAGES,"items":stage}}))
}

pub fn save_schema() -> Value {
    shape(
        json!({"crossing":schema(),"checkpoint":{"type":"object","description":"Return the checkpoint unchanged."}}),
    )
}

pub fn take_schema() -> Value {
    let actions = json!({"enum":Action::ALL});
    shape(json!({"version":{"const":1},"crossing":schema(),
        "inputs":{"type":"array","maxItems":MAX_TICKS,"items":fixed(actions,4)},
        "checkpoint":{"type":"object","description":"Use the complete verified checkpoint."}}))
}

pub fn extension_schema() -> Value {
    let options: Vec<_> = std::iter::once(None).chain(Action::ALL.map(Some)).collect();
    let action = json!({"enum":options});
    shape(
        json!({"take":take_schema(),"steps":{"type":"array","minItems":1,
        "maxItems":MAX_EXTENSION,"items":fixed(action,4)}}),
    )
}

pub fn retake_schema() -> Value {
    shape(json!({"take":take_schema(),"crossing":schema()}))
}

pub fn placement_schema() -> Value {
    let region = integer(i32::MIN.into(), i32::MAX.into());
    let local = integer(0, crate::space3::REGION - 1);
    shape(json!({"version":{"const":1},
        "anchor":shape(json!({"region":fixed(region,3),"local":fixed(local,3)})),
        "first_tick":{"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$","description":"Decimal u64. Reserve the complete mission clock."},
        "cell_metres":{"enum":[1,2,4,8,16]}
    }))
}

pub fn handoff_schema() -> Value {
    shape(json!({"placement":placement_schema(),"recording":{"oneOf":[schema(),take_schema()]}}))
}
