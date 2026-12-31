use super::*;
use brief::{Brief, EXAMPLE, MAX_NAME, MAX_STEPS};

fn steps_schema() -> Value {
    let seat = num(1, 4);
    let item = json!({"enum":ITEMS});
    let amount = num(1, PACK.into());
    let cell = array(num(0, 511), 2, 2);
    let name =
        json!({"type":"string","minLength":1,"maxLength":MAX_NAME,"pattern":"^[a-z][a-z0-9_-]*$"});
    let stock = object(json!({"player":seat,"item":item,"count":amount}));
    let walk = object(json!({"player":seat,"to":cell}));
    let build = object(json!({"player":seat,"kind":structures(),"name":name,"at":cell}));
    let give = object(json!({"player":seat,"to":{"oneOf":[seat,name]},"item":item,"count":amount}));
    let take = object(json!({"player":seat,"from":name,"item":item,"count":amount}));
    let order = object(json!({"player":seat,"task":task_schema()}));
    let step = json!({"oneOf":[
        object(json!({"stock":stock})),object(json!({"walk":walk})),
        object(json!({"build":build})),object(json!({"give":give})),
        object(json!({"take":take})),object(json!({"order":order})),
        object(json!({"advance":num(1,MAX_ADVANCE.into())}))]});
    array(step, 1, MAX_STEPS)
}

pub fn brief_schema() -> Value {
    let mut root = object(json!({"version":{"const":1},"steps":steps_schema()}));
    root["properties"]["map"] = map_schema();
    root
}

fn extension_schema() -> Value {
    let last = FIRST_BUILDING + MAX_BUILDINGS as Id - 1;
    let depot = object(json!({"storehouse":num(FIRST_BUILDING.into(),last.into())}));
    object(
        json!({"version":{"const":1},"supply":{"oneOf":[{"const":"gather"},depot]},"steps":steps_schema()}),
    )
}

pub(super) fn example() -> Value {
    json!({"camp_brief":serde_json::from_str::<Value>(EXAMPLE).expect("Embedded building example"),
        "extension_schema":extension_schema(),
        "camp_extension":serde_json::from_str::<Value>(include_str!("../../../settlement/content/quay-lodge.json")).expect("Embedded extension"),
        "brief_schema":brief_schema(),"max_brief_bytes":MAX_BYTES,"max_plan_bytes":MAX_BYTES,
        "max_inputs":MAX_ACTIONS,"stock_order":ITEMS,"cells_per_metre":4,
        "default_map":"camp sample","step_unit":"zero-based, half-open input range"})
}

pub(super) fn compose(input: impl Read) -> Result<(u8, Value), Fault> {
    let source = crate::read_input(input, MAX_BYTES as u64)?;
    let brief = Brief::read(&source).map_err(Fault::new)?;
    match brief.compose() {
        Ok(p) => Ok((0, json!(p))),
        Err(problem) => Ok((3, json!({"problem":problem}))),
    }
}
