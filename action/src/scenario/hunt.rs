use super::Fault;
use serde_json::{Value, json};
use std::{io::Read, time::Instant};
use taktvale_expedition::hunt::*;

fn int(a: i64, b: i64) -> Value {
    json!({"type":"integer","minimum":a,"maximum":b})
}
fn shape(props: Value) -> Value {
    let required: Vec<_> = props.as_object().unwrap().keys().collect();
    json!({"type":"object","required":required,"additionalProperties":false,"properties":props})
}
fn array(items: Value, min: usize, max: usize) -> Value {
    json!({"type":"array","minItems":min,"maxItems":max,"items":items})
}
pub fn schema() -> Value {
    let sample = json!({"type":"array","minItems":4,"maxItems":4,"prefixItems":[int(1,8),int(-16384,16384),int(0,24576),int(0,24576)],"items":false});
    let weapon = shape(
        json!({"windup":int(1,180),"recovery":int(1,180),"cost":int(1,100),"damage":int(1,100),"radius":int(1,8192),"path":array(sample,1,MAX_PATH)}),
    );
    let attack = shape(
        json!({"kind":{"enum":["sweep","crash","ripple"]},"windup":int(1,600),"active":int(2,120),"recovery":int(1,600),
        "reach":int(1,49152),"radius":int(1,12288),"damage":int(1,100)}),
    );
    let mut boss = shape(
        json!({"health":int(1,1_000_000),"pace":int(0,384),"approach":int(1,600),"moves":array(attack,1,MAX_MOVES)}),
    );
    let cycle = array(int(0, MAX_MOVES as i64 - 1), 1, MAX_CYCLE);
    let shift = shape(json!({"at_hp":int(1,999_999),"cycle":cycle}));
    boss["properties"]["phases"] = shape(json!({
        "opening":cycle,"shifts":array(shift,1,MAX_SHIFTS)
    }));
    let t = i64::from(MAX_TICKS);
    let mut span = json!({"slot":int(0,3),"tick":int(0,t-1),"ticks":int(1,t)});
    let offline = array(shape(span.clone()), 0, MAX_EDITS);
    span["command"] = shape(
        json!({"x":int(-1,1),"z":int(-1,1),"button":{"enum":["wait","light","heavy","dodge","jump"]}}),
    );
    let mut script = shape(
        json!({"format":{"const":1},"rules":{"enum":[1,2,3]},"content":{"const":1},
        "repeat":{"type":"boolean"},"ticks":int(1,t),"boss":boss,
        "weapons":shape(json!({"light":weapon,"heavy":weapon})),
        "overrides":array(shape(span),0,MAX_EDITS),"offline":offline}),
    );
    require_phases(&mut script);
    script
}

pub(super) fn require_phases(schema: &mut Value) {
    schema["if"] = json!({"properties":{"rules":{"const":3}}});
    schema["then"] = json!({"properties":{"boss":{"required":["phases"]}}});
    schema["else"] = json!({"properties":{"boss":{"not":{"required":["phases"]}}}});
}

fn fault(e: Error) -> Fault {
    Fault::new(e.code())
}

fn inspect(mut h: Hunt, tick: u32) -> Result<Value, Fault> {
    if tick >= h.script().ticks {
        return Err(Fault::new("invalid_tick"));
    }
    for _ in 0..tick {
        h.step(h.scripted()).map_err(fault)?;
    }
    let before = *h.state();
    let orders = h.scripted();
    let (events, checks) = h.inspect(orders).map_err(fault)?;
    let after = h.state();
    let zones = h.zones(after.boss, tick);
    let active = after.boss.cast.map(|c| h.pattern(c.index));
    Ok(
        json!({"version":1,"encounter":h.script().digest(),"tick":tick,"before":before,"orders":orders,
        "events":events,"after":after,"hit_zones":zones,"move":active,"checks":checks}),
    )
}

fn replay(mut h: Hunt, timed: bool) -> Result<(Value, Option<Value>), Fault> {
    let mut log = Transcript::new(&h);
    let mut times = Vec::new();
    if timed {
        times.reserve_exact(h.script().ticks as usize)
    }
    let mut probes = 0;
    for tick in 0..h.script().ticks {
        let orders = h.scripted();
        let e = if timed {
            let start = Instant::now();
            let (e, checks) = h.inspect(orders).map_err(fault)?;
            times.push((start.elapsed().as_nanos() as u64, tick));
            probes += checks.len();
            e
        } else {
            h.step(orders).map_err(fault)?
        };
        log.add(orders, h.state(), &e);
    }
    let report = json!({"version":1,"encounter":h.script().digest(),"trace":log.digest(),
            "summary":log.summary(),"final":h.state()});
    let profile = if timed {
        times.sort_unstable();
        let q = |p: usize| times[(times.len() * p).div_ceil(100) - 1].0;
        let slow: Vec<_> = times
            .iter()
            .rev()
            .take(16)
            .map(|(ns, t)| json!({"tick":t,"ns":ns}))
            .collect();
        Some(
            json!({"scope":"inspect_step","samples":times.len(),"checks":probes,"p50_ns":q(50),
            "p95_ns":q(95),"p99_ns":q(99),"max_ns":q(100),"slowest":slow}),
        )
    } else {
        None
    };
    Ok((report, profile))
}

pub fn execute(mut args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    let sample = args.last().is_some_and(|s| s == "--sample");
    if sample {
        args.pop();
    }
    let selected = match &args[1..] {
        [op] if op == "schema" && !sample => {
            return Ok((
                0,
                json!({"version":1,"schema":schema(),"max_bytes":MAX_BYTES,
            "slots":PLAYERS,"hz":60,"metre":4096,"max_ticks":MAX_TICKS,"path":["window","side","height","forward"],
            "operations":["schema","sample","run","inspect","profile"]}),
            ));
        }
        [op] if op == "sample" && !sample => {
            return Ok((
                0,
                json!({"encounter":Script::read(SAMPLE.as_bytes()).map_err(fault)?}),
            ));
        }
        [op] if op == "run" || op == "profile" => None,
        [op, t] if op == "inspect" => {
            Some(t.parse::<u32>().map_err(|_| Fault::new("invalid_tick"))?)
        }
        _ => return Err(Fault::new("usage")),
    };
    let data;
    let bytes = if sample {
        SAMPLE.as_bytes()
    } else {
        data = crate::read_input(input, MAX_BYTES as u64)?;
        &data
    };
    let h = Hunt::read(bytes).map_err(fault)?;
    if let Some(tick) = selected {
        return Ok((0, inspect(h, tick)?));
    }
    let (mut report, _) = replay(h, false)?;
    if args[1] == "profile" {
        let (other, timing) = replay(Hunt::read(bytes).map_err(fault)?, true)?;
        let equal = other == report;
        report["profile"] = json!(timing);
        report["instrumented_trace"] = other["trace"].clone();
        report["matches"] = json!(equal);
        if !equal {
            return Ok((3, report));
        }
    }
    Ok((
        if report["summary"]["defeats"] == 0 {
            5
        } else {
            0
        },
        report,
    ))
}
