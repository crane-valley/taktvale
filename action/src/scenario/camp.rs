mod author;
pub use author::brief_schema;

use super::Fault;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use taktvale_action::camp::*;

fn object(props: Value) -> Value {
    let required: Vec<_> = props.as_object().unwrap().keys().collect();
    json!({"type":"object","additionalProperties":false,"required":required,"properties":props})
}
fn num(min: i64, max: i64) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}
fn array(item: Value, min: usize, max: usize) -> Value {
    json!({"type":"array","items":item,"minItems":min,"maxItems":max})
}

fn map_schema() -> Value {
    let cell = array(num(0, 511), 2, 2);
    let stock = array(num(0, 32), 5, 5);
    let n = num(1, i64::from(u32::MAX));
    let recipes =
        object(json!({"board":stock,"axe":stock,"hearth":stock,"storehouse":stock,"cabin":stock}));
    let source = object(
        json!({"id":num(100,9999),"item":{"enum":["timber","stone","fruit"]},"at":cell,"capacity":num(1,32),"period":num(1,MAX_ADVANCE.into())}),
    );
    object(
        json!({"format":{"const":1},"rules":{"const":1},"content":n,"spawn":array(cell.clone(),4,4),
        "sources":array(source,0,96),"recipes":recipes}),
    )
}

fn structures() -> Value {
    json!({"enum":["hearth","storehouse","cabin"]})
}

fn task_schema() -> Value {
    let cell = array(num(0, 511), 2, 2);
    let item = json!({"enum":ITEMS});
    let n = num(1, i64::from(u32::MAX));
    let build = object(json!({"kind":structures(),"at":cell}));
    let give = object(json!({"to":n,"item":item,"count":num(0,255)}));
    let take = object(json!({"from":n,"item":item,"count":num(0,255)}));
    json!({"oneOf":[
        object(json!({"walk":array(num(-8,8),2,2)})),object(json!({"gather":n})),
        object(json!({"craft":item})),object(json!({"build":build})),object(json!({"give":give})),
        object(json!({"take":take})),{"const":"eat"}]})
}

pub fn schema() -> Value {
    let n = num(1, i64::from(u32::MAX));
    let key = json!({"type":"array","minItems":3,"maxItems":3,"prefixItems":[num(1,4),n,n],"items":false});
    let map = map_schema();
    let task = task_schema();
    let mode =
        object(json!({"chunk":num(0,3),"mode":{"enum":["active","low","sleep","unloaded"]}}));
    let request = object(json!({"id":key,"task":task}));
    let input = json!({"oneOf":[object(json!({"issue":request})),object(json!({"advance":num(1,MAX_ADVANCE.into())})),
        object(json!({"set":mode})),object(json!({"ack":key})),object(json!({"renew":object(json!({"player":num(1,4),"generation":n}))}))]});
    object(json!({"map":map,"inputs":array(input,0,MAX_ACTIONS)}))
}

pub(super) struct History(Sha256);

impl History {
    pub(super) fn new(camp: &Camp) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"TV-camp-1");
        hash.update(camp.map().digest());
        Self(hash)
    }

    pub(super) fn record(
        &mut self,
        camp: &Camp,
        input: Input,
        reply: &Reply,
    ) -> Result<(), &'static str> {
        if !camp.ledger().balanced {
            return Err("unbalanced_stock");
        }
        self.0.update(serde_json::to_vec(&(input, reply)).unwrap());
        Ok(())
    }

    pub(super) fn digest(&self) -> String {
        format!("{:x}", self.0.clone().finalize())
    }
}

fn replay(plan: Plan, inspect: Option<usize>) -> Result<(u8, Value), Fault> {
    if inspect.is_some_and(|n| n >= plan.inputs.len()) {
        return Err(Fault::new("invalid_index"));
    }
    let mut camp = Camp::new(plan.map).map_err(Fault::new)?;
    let mut history = History::new(&camp);
    let mut counts = std::collections::BTreeMap::new();
    let mut last = None;
    let mut committed = 0usize;
    let mut refused = 0usize;
    let mut crossings = 0usize;
    for (index, input) in plan.inputs.into_iter().enumerate() {
        let selected = inspect == Some(index);
        let before = selected.then(|| camp.view());
        let reply = camp.apply(input);
        if let Err(reason) = history.record(&camp, input, &reply) {
            return Ok((3, json!({"index":index,"reason":reason})));
        }
        if reply.status != Status::Cached {
            for r in &reply.receipts {
                committed += 1;
                refused += usize::from(matches!(r.effect, Effect::Refused(_)));
                crossings += usize::from(chunk(r.from) != chunk(r.to));
            }
        }
        let status = serde_json::to_value(reply.status).unwrap();
        *counts
            .entry(status.as_str().unwrap().to_owned())
            .or_insert(0usize) += 1;
        if selected {
            return Ok((
                0,
                json!({"index":index,"input":input,"before":before,"reply":reply,"after":camp.view(),
                "trace":history.digest()}),
            ));
        }
        last = Some(reply);
    }
    Ok((
        0,
        json!({"trace":history.digest(),"final":camp.view(),"last":last,
        "summary":{"committed":committed,"refused":refused,"crossings":crossings,"statuses":counts}}),
    ))
}

pub fn execute(mut args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    let sample = args.last().is_some_and(|x| x == "--sample");
    if sample {
        args.pop();
    }
    let inspect = match &args[1..] {
        [op] if op == "brief" && !sample => return Ok((0, author::example())),
        [op] if op == "compose" && !sample => return author::compose(input),
        [op] if op == "sample" && !sample => {
            return Ok((
                0,
                json!({"plan":serde_json::from_str::<Value>(SAMPLE).unwrap()}),
            ));
        }
        [op] if op == "schema" && !sample => {
            return Ok((
                0,
                json!({"schema":schema(),"version":1,"max_bytes":MAX_BYTES,
            "cells_per_metre":4,"chunk_side":SIDE,"stock_order":ITEMS,"pack":PACK,"storage":STORAGE,
            "cache":HISTORY,"ahead":LEAD,"sample":"camp sample"}),
            ));
        }
        [op] if op == "run" => None,
        [op, n] if op == "inspect" => Some(n.parse().map_err(|_| Fault::new("invalid_index"))?),
        _ => return Err(Fault::new("usage")),
    };
    let data;
    let bytes = if sample {
        SAMPLE.as_bytes()
    } else {
        data = crate::read_input(input, MAX_BYTES as u64)?;
        &data
    };
    replay(Plan::read(bytes).map_err(Fault::new)?, inspect)
}
