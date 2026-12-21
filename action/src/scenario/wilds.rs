use super::{Fault, decode};
use serde_json::{Value, json};
use std::io::Read;
use taktvale_action::wilds::*;

fn num(lo: i64, hi: i64) -> Value {
    json!({"type":"integer","minimum":lo,"maximum":hi})
}
fn list(item: Value, lo: usize, hi: usize) -> Value {
    json!({"type":"array","items":item,"minItems":lo,"maxItems":hi})
}
fn object(fields: Value) -> Value {
    let keys = fields.as_object().unwrap().keys().collect::<Vec<_>>();
    json!({"type":"object","required":keys,"properties":fields,"additionalProperties":false})
}
pub fn schema() -> Value {
    let n = i64::from(MAX_STEPS);
    let leg = object(json!({"ticks":num(1,n),"step":list(num(-512,512),2,2)}));
    let path = object(json!({"slot":num(0,31),
        "start":list(num(i64::from(-RADIUS*SIDE),i64::from((RADIUS+1)*SIDE-1)),2,2),
        "legs":list(leg,1,MAX_LEGS)}));
    object(
        json!({"version":{"const":1},"seed":num(0,i64::from(u32::MAX)),
        "radius":num(1,i64::from(RADIUS)),"herd":num(1,MAX_HERD as i64),
        "ticks":num(1,n),"paths":list(path,1,MAX_PATHS)}),
    )
}
pub fn query_schema() -> Value {
    let t = num(0, i64::from(MAX_STEPS));
    let rev = object(json!({"tick":t,"digest":{"type":"string","pattern":"^[0-9a-f]{64}$"}}));
    object(
        json!({"world":schema(),"region":list(num(i64::from(-RADIUS),i64::from(RADIUS)),2,2),
        "tick":t,"since":{"anyOf":[{"type":"null"},rev]},"max_bytes":num(512,MAX_REPLY as i64)}),
    )
}
fn run(plan: Plan) -> Result<Value, &'static str> {
    let ticks = plan.ticks;
    plan.budget(ticks)?;
    let cells = plan.cells();
    let mut w = World::new(plan)?;
    w.advance_to(ticks)?;
    Ok(
        json!({"version":1,"cells":cells,"tick":w.tick(),"counts":w.counts(),"active":w.active_len(),
        "sleeping":w.sleeping_len(),"schedule":w.schedule(),"state":w.digest()}),
    )
}
pub fn execute(args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    let example = || Plan::read(SAMPLE.as_bytes()).unwrap();
    let data = match &args[1..] {
        [op] if op == "schema" => json!({"version":1,"world":schema(),"query":query_schema(),
            "region_units":SIDE,"units_per_metre":taktvale_action::space3::METRE,"hz":60,
            "max_bytes":MAX_INPUT,"max_reply":MAX_REPLY,"max_animal_steps":MAX_WORK}),
        [op] if op == "sample" => json!({"world":example(),"query":Query{world:example(),
            region:[-1,0],tick:0,since:None,max_bytes:MAX_REPLY}}),
        [op, flag] if op == "run" && flag == "--sample" => run(example()).map_err(Fault::new)?,
        [op] if op == "run" => {
            let bytes = crate::read_input(input, MAX_INPUT as u64)?;
            run(Plan::read(&bytes).map_err(Fault::new)?).map_err(Fault::new)?
        }
        [op] if op == "query" => {
            let bytes = crate::read_input(input, MAX_INPUT as u64)?;
            let q: Query = decode(&bytes, "invalid_wilds_query")?;
            q.replay().map_err(Fault::new)?
        }
        _ => return Err(Fault::new("usage")),
    };
    Ok((0, data))
}
