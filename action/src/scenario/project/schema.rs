use super::super::{camp as village, frontier as journey};
use super::*;

fn source(name: &str, value: Value) -> Value {
    json!({"type":"object","properties":{(name):value},"required":[name],"additionalProperties":false})
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Check,
    Inspect,
    Store,
}

fn change(max: u32) -> Value {
    json!({"type":"object","additionalProperties":false,
        "description":"Copy the exact difference, with unequal values. Input index is boundary minus one, or null at boundary zero. The boundary cannot exceed either end.",
        "required":["kind","boundary","input_index","path","expected","observed"],
        "properties":{"kind":{"enum":["input","events","state","placement"]},
            "boundary":{"type":"integer","minimum":0,"maximum":max},
            "input_index":{"type":["integer","null"],"minimum":0,"maximum":max-1},
            "path":{"type":"string","pattern":"^(/|$)"},"expected":{},"observed":{}},
        "if":{"properties":{"boundary":{"const":0}}},
        "then":{"properties":{"kind":{"enum":["state","placement"]},"input_index":{"type":"null"}}},
        "else":{"properties":{"kind":{"enum":["input","events","state"]},"input_index":{"type":"integer"}}}})
}

fn expectation<R: Replay>() -> Value {
    let end = json!({"type":"object","additionalProperties":false,
        "required":["boundary","outcome"],"properties":{
            "boundary":{"type":"integer","minimum":0,"maximum":R::MAX},"outcome":{"const":R::SUCCESS}}});
    let mut event = change(R::MAX);
    event["properties"]["kind"] = json!({"const":"events"});
    event["properties"]["boundary"]["minimum"] = json!(1);
    json!({"type":"object","additionalProperties":false,
        "description":"Check only. Require the exact first change and both successful end boundaries. Optionally pin the first ordered event change too.",
        "required":["first_difference","expected","observed"],
        "properties":{"first_difference":change(R::MAX),"first_event_difference":event,
            "expected":end,"observed":end}})
}

fn game<R: Replay>(definition: &str, operation: Operation) -> Value {
    let source = json!({"$ref":format!("#/$defs/{definition}")});
    let mut schema = json!({"type":"object","properties":{
        "version":{"const":1},"game":{"const":R::GAME},"observed":source},
        "required":["version","game","observed"],"additionalProperties":false});
    if operation == Operation::Store {
        for name in ["from", "through"] {
            schema["properties"][name] = json!({"type":"integer","minimum":0,"maximum":R::MAX});
            schema["required"].as_array_mut().unwrap().push(json!(name));
        }
    } else {
        schema["properties"]["expected"] = source;
        if operation == Operation::Check {
            schema["properties"]["expect"] = expectation::<R>();
            schema["dependentRequired"] = json!({"expect":["expected"]});
        }
    }
    schema
}

fn project(root: &mut Value, operation: Operation) -> Value {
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
    json!({"oneOf":[game::<expedition::Expedition>("expedition",operation),game::<settlement::Settlement>("settlement",operation)]})
}

pub(crate) fn request_schema(root: &mut Value, check: bool) -> Value {
    project(
        root,
        if check {
            Operation::Check
        } else {
            Operation::Inspect
        },
    )
}

pub(crate) fn store_schema(root: &mut Value) -> Value {
    project(root, Operation::Store)
}

pub(super) fn describe_store() -> Value {
    let mut root = json!({});
    let mut schema = store_schema(&mut root);
    schema["$defs"] = root["$defs"].take();
    crate::commands::share_weapons(&mut schema);
    json!({"version":1,"schema":schema,"max_bytes":MAX_BYTES,
        "operations":["recover","write"],"mcp":["mcp","--project-store","DIR"],
        "write_requires":"host_approval","directory":"existing","automatic_retry":false})
}

const DIFFERENCES: [&str; 5] = [
    "first_difference",
    "first_input_difference",
    "first_event_difference",
    "first_state_difference",
    "first_placement_difference",
];

fn result_schema() -> Value {
    let boundary = json!({"type":"integer","minimum":0,"maximum":MAX_BOUNDARY});
    let mut comparison = json!({"type":["object","null"],
        "required":["through","placement_compared","revision_changed","content_changed"],
        "properties":{"through":boundary,"placement_compared":{"type":"boolean"},
            "revision_changed":{"type":"boolean"},"content_changed":{"type":"boolean"},
            "expectation_matched":{"type":"boolean"}}});
    for key in DIFFERENCES {
        comparison["required"]
            .as_array_mut()
            .unwrap()
            .push(json!(key));
        comparison["properties"][key] =
            json!({"oneOf":[{"type":"null"},{"$ref":"#/$defs/change"}]});
    }
    let side = json!({"type":"object",
        "required":["source","revision","outcome","position","state","trace","view"],
        "properties":{"source":{"type":"string"},"revision":{"type":"string"},
            "outcome":{"enum":["prefix","won","frozen","unfinished","verified_checkpoint","plan_replayed"]},
            "position":{"type":"object","required":["kind","boundary","at_end"],
                "properties":{"kind":{"type":"string"},"boundary":boundary,"at_end":{"type":"boolean"}}},
            "state":{"type":"string"},"trace":{"type":"string"},"view":{"type":"object"},
            "transition":{"type":["object","null"]}}});
    json!({"type":"object","description":"Assembled check or inspect result, after paging.",
        "$defs":{"side":side,"change":change(MAX_BOUNDARY)},
        "required":["api","status"],
        "oneOf":[{"required":["error"]},
            {"required":["version","operation","game","requested_boundary","observed","expected","comparison","unavailable"]}],
        "properties":{"api":{"const":1},"version":{"const":1},
            "status":{"enum":["ok","error","invalid","failed","refused","incomplete"]},
            "error":{"type":"object","required":["code"],"properties":{
                "code":{"type":"string"},"field":{"type":"string"},"location":{"type":"array","items":{"type":"integer"}}}},
            "operation":{"enum":["check","inspect"]},"game":{"enum":["emberford","alder-reach"]},
            "requested_boundary":{"oneOf":[boundary,{"type":"null"}]},
            "observed":{"$ref":"#/$defs/side"},"expected":{"oneOf":[{"$ref":"#/$defs/side"},{"type":"null"}]},
            "comparison":comparison,"unavailable":{"type":["object","null"],"required":["code","side","boundary"],
                "properties":{"code":{"const":"prefix_unavailable"},"side":{"enum":["observed","expected","both"]},
                    "boundary":{"type":"integer","minimum":1}}}}})
}

pub(super) fn describe() -> Value {
    let mut root = json!({});
    let mut schema = request_schema(&mut root, true);
    schema["$defs"] = root["$defs"].take();
    crate::commands::share_weapons(&mut schema);
    json!({"version":1,"schema":schema,"read_only":true,"max_bytes":MAX_BYTES,
    "operations":["check","inspect","source","schema"],"mcp":["mcp","--projects"],
    "schema_for":"check","inspect_omits":["expect"],"result_schema":result_schema(),"max_document_bytes":crate::mcp::MAX_DOCUMENT,
    "exit_codes":{"ok":0,"error":1,"invalid":2,"failed":3,"refused":4,"incomplete":5},
    "comparison":{"through":"last shared boundary","difference":{"$ref":"#/result_schema/$defs/change"},
        "nullable":DIFFERENCES,
        "expectation_matched":"boolean when expect is supplied"},
    "limits":{
        "emberford":{"editor_source":"mission","sample_matches_source":true,"max_boundary":frontier::MAX_TICKS,"mission_bytes":frontier::MAX_BYTES,"save_bytes":frontier::MAX_SAVE,
          "brief_bytes":frontier::compose::MAX_BRIEF,"sheet_bytes":frontier::compose::MAX_BYTES,"world_save_bytes":frontier::world::MAX_WORLD_SAVE},
        "alder-reach":{"editor_source":"brief","sample_matches_source":false,"max_boundary":camp::MAX_ACTIONS,"plan_bytes":camp::MAX_BYTES,"brief_bytes":camp::MAX_BYTES}
    }})
}
