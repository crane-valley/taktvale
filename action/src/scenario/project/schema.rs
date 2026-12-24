use super::super::{camp as village, frontier as journey};
use super::*;

fn source(name: &str, value: Value) -> Value {
    json!({"type":"object","properties":{(name):value},"required":[name],"additionalProperties":false})
}

fn game(name: &str, definition: &str) -> Value {
    let source = json!({"$ref":format!("#/$defs/{definition}")});
    json!({"type":"object","properties":{
        "version":{"const":1},"game":{"const":name},"expected":source,"observed":source},
        "required":["version","game","observed"],"additionalProperties":false})
}

pub(crate) fn request_schema(root: &mut Value) -> Value {
    let mut save = journey::save_schema();
    save["properties"]["mission"] = json!({"$ref":"#/$defs/mission"});
    let mut brief = journey::brief_schema();
    brief["properties"]["mission"] = json!({"$ref":"#/$defs/mission"});
    let mut world = journey::world::world_save_schema();
    world["properties"]["expedition"] = json!({"$ref":"#/$defs/save"});
    let sample = source("sample", json!({"const":true}));
    root["$defs"] = json!({
        "mission":journey::schema(), "save":save,
        "expedition":{"oneOf":[sample,source("mission",json!({"$ref":"#/$defs/mission"})),
            source("brief",brief),source("save",json!({"$ref":"#/$defs/save"})),source("world_save",world)]},
        "settlement":{"oneOf":[sample,source("plan",village::schema()),source("brief",village::brief_schema())]}
    });
    json!({"oneOf":[game(expedition::Expedition::GAME,"expedition"),game(settlement::Settlement::GAME,"settlement")]})
}

pub(super) fn describe() -> Value {
    let mut root = json!({});
    let mut schema = request_schema(&mut root);
    schema["$defs"] = root["$defs"].take();
    crate::commands::share_weapons(&mut schema);
    json!({"version":1,"schema":schema,"read_only":true,"max_bytes":MAX_BYTES,
    "operations":["check","inspect"],"mcp":["mcp","--projects"],
    "limits":{
        "emberford":{"max_boundary":frontier::MAX_TICKS,"mission_bytes":frontier::MAX_BYTES,"save_bytes":frontier::MAX_SAVE,
          "brief_bytes":frontier::compose::MAX_BRIEF,"sheet_bytes":frontier::compose::MAX_BYTES,"world_save_bytes":frontier::world::MAX_WORLD_SAVE},
        "alder-reach":{"max_boundary":camp::MAX_ACTIONS,"plan_bytes":camp::MAX_BYTES,"brief_bytes":camp::MAX_BYTES}
    }})
}
