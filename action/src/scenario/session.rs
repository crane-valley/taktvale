//! Offline delivery schedules exercise the same admission code as a host.
use super::{Fault, Input, Scenario, decode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::session::{ATTEMPTS, Decision, Delivery, Session, WINDOW};

pub const SAMPLE: &str = include_str!("../../examples/session.json");
pub const MAX_DELIVERIES: usize = 256;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Arrival {
    at: u32,
    delivery: Delivery,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    version: u8,
    session: u32,
    scenario: Scenario,
    deliveries: Vec<Arrival>,
}

pub fn schema() -> Value {
    let mut base: Value = serde_json::from_str(crate::SCHEMA).unwrap();
    let fields = base.as_object_mut().unwrap();
    let defs = fields.remove("$defs").unwrap();
    fields.remove("$schema");
    base["properties"]["fighters"]["minItems"] = json!(3);
    base["properties"]["fighters"]["contains"] = json!({"properties":{"side":{"const":"player"}}});
    base["properties"]["fighters"]["minContains"] = json!(2);
    let action = base["properties"]["commands"]["items"]["properties"]["action"].clone();
    base["properties"]["commands"]["maxItems"] = json!(0);
    let word = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    json!({
        "$defs":defs,"type":"object","additionalProperties":false,
        "required":["version","session","scenario","deliveries"],
        "properties":{
            "version":{"const":1},"session":word,"scenario":base,
            "deliveries":{"type":"array","maxItems":MAX_DELIVERIES,"items":{
                "type":"object","additionalProperties":false,"required":["at","delivery"],
                "properties":{"at":{"type":"integer","minimum":0,"maximum":super::MAX_TICKS-1},
                "delivery":{"type":"object","additionalProperties":false,
                    "required":["session","actor","connection","operation"],
                    "properties":{"session":word,"actor":{"type":"array","minItems":2,"maxItems":2,
                            "prefixItems":[{"type":"integer","minimum":0,"maximum":u8::MAX},
                                {"type":"integer","minimum":0,"maximum":u16::MAX}]},"connection":word,
                        "operation":{"oneOf":[
                            {"type":"object","additionalProperties":false,"required":["kind","target","action"],
                             "properties":{"kind":{"const":"input"},"target":word,"action":action}},
                            {"type":"object","additionalProperties":false,"required":["kind"],
                             "properties":{"kind":{"enum":["disconnect","reconnect"]}}}
                        ]}
                    }
                }}
            }}
        }
    })
}

pub fn description() -> Value {
    json!({"version":1,"schema":schema(), "sample":serde_json::from_str::<Value>(SAMPLE).unwrap(),
        "max_deliveries":MAX_DELIVERIES,"window":WINDOW,"attempts_per_tick":ATTEMPTS,
        "operations":["input","disconnect","reconnect"],"initial_connection":1})
}

pub fn run(data: &[u8]) -> Result<(u8, Value), Fault> {
    let Script {
        version,
        session,
        mut scenario,
        deliveries,
    } = decode(data, "invalid_session")?;
    if version != 1 {
        return Err(Fault::new("unsupported_version"));
    }
    let (arena, _) = scenario.initial()?;
    if !scenario.commands.is_empty() || arena.ready_players().count() < 2 {
        return Err(Fault::at("invalid_session", "scenario"));
    }
    if deliveries.len() > MAX_DELIVERIES
        || deliveries.iter().any(|a| a.at >= scenario.ticks)
        || deliveries.windows(2).any(|p| p[0].at > p[1].at)
    {
        return Err(Fault::at("invalid_schedule", "deliveries"));
    }
    let mut host = Session::new(session, arena);
    let mut pending = deliveries.iter().peekable();
    let mut receipts = Vec::new();
    let mut log = Vec::new();
    let mut frames = Vec::new();
    let mut snapshots = Vec::new();
    for t in 0..scenario.ticks {
        while let Some(arrival) = pending.next_if(|a| a.at == t) {
            receipts.push(host.deliver(arrival.delivery));
        }
        let (frame, records) = host.advance().map_err(|_| Fault::new("session_step"))?;
        for r in &records {
            if let Decision::Accepted(action) = r.decision {
                scenario.commands.push(Input {
                    tick: t,
                    actor: r.actor,
                    action,
                });
            }
        }
        frames.push(frame);
        log.push(records);
        if host.boundary().is_multiple_of(3) || host.boundary() == scenario.ticks {
            snapshots.push(json!({"tick":host.boundary(),"state":host.snapshot().to_vec()}));
        }
    }
    let (goals, replayed) = scenario.simulate()?;
    if frames != replayed {
        return Err(Fault::new("session_diverged"));
    }
    let (status, trace) = crate::response(Ok(scenario.trace(goals, frames)));
    Ok((
        status,
        json!({"version":version,"session":session,"deliveries":deliveries,
        "receipts":receipts,"decisions":log,"snapshots":snapshots,"scenario":scenario,
        "trace":trace,"replay_match":true}),
    ))
}
