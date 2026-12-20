//! Compare the effects a client presented to the authority's ordered log.
use super::{Fault, decode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{Event, SLOTS};

pub const MAX_BYTES: u64 = 524_288;
const LIMIT: usize = 1_024;
const LINKS: usize = 64;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    tick: u32,
    connection: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Commit {
    tick: u32,
    event: Event,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Effect {
    tick: u32,
    connection: u32,
    index: u32,
    event: Event,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    version: u8,
    slot: u8,
    through: u32,
    connections: Vec<Link>,
    confirmed: Vec<Commit>,
    applied: Vec<Effect>,
}

pub fn schema() -> Value {
    let n = json!({"type":"integer","minimum":0,"maximum":u32::MAX});
    let actor = json!({"type":"array","minItems":2,"maxItems":2,"prefixItems":[
        {"type":"integer","minimum":0,"maximum":u8::MAX},
        {"type":"integer","minimum":0,"maximum":u16::MAX}]});
    let event = json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["death"],"properties":{"death":actor}},
        {"type":"object","additionalProperties":false,"required":["hit"],"properties":{
            "hit":{"type":"object","additionalProperties":false,"required":["target","attacker","start","window"],
                "properties":{"target":actor,"attacker":actor,"start":n,"window":{"type":"integer","minimum":0,"maximum":u8::MAX}}}}}
    ]});
    json!({"$defs":{"event":event},"type":"object","additionalProperties":false,
        "required":["version","slot","through","connections","confirmed","applied"],
        "properties":{
            "version":{"const":1},"slot":{"type":"integer","minimum":0,"maximum":SLOTS-1},"through":n,
            "connections":{"type":"array","minItems":1,"maxItems":LINKS,"items":{
                "type":"object","additionalProperties":false,"required":["tick","connection"],
                "properties":{"tick":n,"connection":n}}},
            "confirmed":{"type":"array","minItems":1,"maxItems":LIMIT,"items":{
                "type":"object","additionalProperties":false,"required":["tick","event"],
                "properties":{"tick":n,"event":{"$ref":"#/$defs/event"}}}},
            "applied":{"type":"array","maxItems":LIMIT+1,"items":{
                "type":"object","additionalProperties":false,"required":["tick","connection","index","event"],
                "properties":{"tick":n,"connection":n,"index":n,"event":{"$ref":"#/$defs/event"}}}}
        }
    })
}

impl Capture {
    fn validate(&self) -> Result<(), Fault> {
        if self.version != 1 {
            return Err(Fault::new("unsupported_version"));
        }
        if self.slot as usize >= SLOTS {
            return Err(Fault::at("invalid_capture", "slot"));
        }
        if !(1..=LINKS).contains(&self.connections.len())
            || self.connections[0].tick != 0
            || self.connections[0].connection != 1
            || self.connections.windows(2).any(|w| w[0].tick >= w[1].tick)
        {
            return Err(Fault::at("invalid_capture", "connections"));
        }
        let mut generation = 0;
        let mut active = false;
        for link in &self.connections {
            if link.tick > self.through
                || link.connection != if active { 0 } else { generation + 1 }
            {
                return Err(Fault::at("invalid_capture", "connections"));
            }
            active = !active;
            if active {
                generation += 1;
            }
        }
        if !(1..=LIMIT).contains(&self.confirmed.len())
            || self.confirmed.iter().any(|e| e.tick >= self.through)
            || self.confirmed.windows(2).any(|w| w[0].tick > w[1].tick)
        {
            return Err(Fault::at("invalid_capture", "confirmed"));
        }
        if self.applied.len() > LIMIT + 1
            || self.applied.iter().any(|e| e.tick > self.through)
            || self.applied.windows(2).any(|w| w[0].tick > w[1].tick)
        {
            return Err(Fault::at("invalid_capture", "applied"));
        }
        Ok(())
    }

    fn difference(&self) -> Option<Value> {
        let mut link = 0;
        for i in 0..self.confirmed.len().max(self.applied.len()) {
            let actual = self.applied.get(i);
            let expected = self.confirmed.get(i);
            let tick = actual.map_or(self.through, |a| a.tick);
            while self
                .connections
                .get(link + 1)
                .is_some_and(|next| next.tick <= tick)
            {
                link += 1;
            }
            let connection = self.connections[link].connection;
            let reason = match (actual, expected) {
                (None, _) => "missing_tail",
                (Some(a), _) if connection == 0 || a.connection != connection => "wrong_connection",
                (Some(a), _) if (a.index as usize) < i => "duplicate",
                (Some(_), None) => "unexpected",
                (Some(a), _) if a.index as usize > i => "gap",
                (Some(a), Some(c)) if a.tick <= c.tick => "early",
                (Some(a), Some(c)) if a.event != c.event => "payload",
                _ => continue,
            };
            return Some(
                json!({"reason":reason,"tick":tick,"connection":connection,"expected_index":i,
                "expected":expected,"observed":actual,
                "source":actual.and_then(|a|self.confirmed.get(a.index as usize))}),
            );
        }
        None
    }
}

pub fn run(bytes: &[u8]) -> Result<(u8, Value), Fault> {
    let capture: Capture = decode(bytes, "invalid_capture")?;
    capture.validate()?;
    let first = capture.difference();
    Ok((
        if first.is_some() { 3 } else { 0 },
        json!({"version":1,"slot":capture.slot,
        "confirmed":capture.confirmed.len(),"applied":capture.applied.len(),
        "through":capture.through,"first":first}),
    ))
}
