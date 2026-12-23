pub mod campaign;
pub mod world;
use super::{Fault, decode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use taktvale_action::{frontier::*, wilds};

fn integer(lo: i64, hi: i64) -> Value {
    json!({"type":"integer","minimum":lo,"maximum":hi})
}
fn list(item: Value, min: usize, max: usize) -> Value {
    json!({"type":"array","minItems":min,"maxItems":max,"items":item})
}
fn shape(keys: Value) -> Value {
    let required = keys.as_object().unwrap().keys().collect::<Vec<_>>();
    json!({"type":"object","properties":keys,"required":required,"additionalProperties":false})
}
fn input_schema() -> Value {
    shape(json!({"x":integer(-1,1),"z":integer(-1,1),
        "button":{"enum":["wait","use","eat","light","heavy","dodge","jump"]}}))
}
pub fn schema() -> Value {
    let point = list(integer(-262144, 262207), 2, 2);
    let name = json!({"type":"string","pattern":"^[a-z0-9-]{1,24}$"});
    let hill = shape(json!({"at":point,"radius":integer(2,96),"rise_cm":integer(-1500,2500)}));
    let prop = shape(json!({"kind":{"enum":["pine","maple","boulder","lantern"]},"at":point}));
    let site = shape(
        json!({"kind":{"enum":["timber","stone","berries","forge","hearth","den","beacon","post"]},"at":point,"id":name}),
    );
    let land = shape(
        json!({"seed":integer(0,i64::from(u32::MAX)),"radius":integer(1,4096),"herd":integer(1,16),
        "river_z":integer(-262144,262144),"half_width":integer(1,18),"hills":list(hill,0,MAX_HILLS),
        "props":list(prop,0,MAX_PROPS),"sites":list(site,4,MAX_SITES)}),
    );
    let cost = list(integer(0, 99), 2, 2);
    let limit = i64::from(MAX_TICKS);
    let hunt = super::hunt::schema();
    let span = shape(
        json!({"slot":integer(0,3),"tick":integer(0,limit-1),"ticks":integer(1,limit),"input":input_schema()}),
    );
    let mut mission = shape(
        json!({"format":{"enum":[1,2]},"rules":hunt["properties"]["rules"],"land":land,"spawn":list(point,4,4),
        "costs":shape(json!({"gear":cost,"fire":cost})),"chill_ticks":integer(15,600),
        "boss":hunt["properties"]["boss"],"weapons":hunt["properties"]["weapons"],"routes":list(list(name,0,MAX_TASKS),4,4),
        "ticks":integer(1,limit),"controls":list(span,0,MAX_SPANS)}),
    );
    super::hunt::require_phases(&mut mission);
    let amount = integer(0, 99);
    mission["properties"]["deployment"] = shape(
        json!({"dispatch":{"type":"string","pattern":"^[0-9a-f]{64}$"},
        "supplies":shape(json!({"timber":amount,"stone":amount,"berries":amount}))}),
    );
    mission["oneOf"] = json!([
        {"properties":{"format":{"const":1}},"not":{"required":["deployment"]}},
        {"properties":{"format":{"const":2}},"required":["deployment"]}
    ]);
    mission
}
pub fn brief_schema() -> Value {
    let limit = i64::from(MAX_TICKS);
    let cue = shape(json!({
        "stage":{"enum":["encounter","return"]},
        "offset":integer(0,limit-1), "slot":integer(0,3),
        "ticks":integer(1,limit), "input":input_schema()
    }));
    let sheet = shape(json!({"version":{"const":1}, "cues":list(cue,0,compose::MAX_CUES)}));
    shape(json!({"mission":schema(), "sheet":sheet}))
}

fn compile_guide(input: impl Read) -> Result<(u8, Value), Fault> {
    let bytes = crate::read_input(input, compose::MAX_BRIEF as u64)?;
    let brief: compose::Brief = decode(&bytes, "invalid_expedition_brief")?;
    if serde_json::to_vec(&brief.sheet).unwrap().len() > compose::MAX_BYTES {
        return Err(Fault::at("input_limit", "sheet"));
    }
    match compose::compose(brief.mission, &brief.sheet) {
        Ok(result) => {
            let mut report = json!(&result);
            report["version"] = json!(1);
            report["compiled"] = json!(true);
            report["won"] = json!(result.stage == Stage::Won);
            Ok((outcome(result.stage), report))
        }
        Err(e) if e.code == "navigation_budget" => Err(Fault::new(e.code)),
        Err(e) => {
            let code = match e.code {
                "composition_diverged" => 1,
                "cue_unreached" => 5,
                _ => 2,
            };
            Ok((code, json!({"version":1,"compiled":false,"error":e})))
        }
    }
}

pub fn save_schema() -> Value {
    let id = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    let lane = json!({"type":"string","pattern":"^[0-9A-Za-z-]*$","maxLength":MAX_TICKS});
    shape(
        json!({"version":{"const":1},"mission":schema(),"source":id,"tick":integer(0,i64::from(MAX_TICKS)),
        "lanes":list(lane,4,4),"trace":id,"state":id}),
    )
}
fn exit(g: &Game) -> u8 {
    outcome(g.state().stage)
}
fn outcome(stage: Stage) -> u8 {
    match stage {
        Stage::Won => 0,
        Stage::Frozen => 3,
        _ => 5,
    }
}
fn boundary(g: &Game) -> Value {
    json!({"game":g.state(),"battle":g.hunt().state(),"survey":g.survey(),"wildlife":g.wildlife().digest()})
}
fn inspect(mut g: Game, t: u32) -> Result<Value, Fault> {
    g.advance_to(t).map_err(Fault::new)?;
    if g.finished() {
        return Err(Fault::new("invalid_tick"));
    }
    let before = boundary(&g);
    let commands = g.scripted();
    let (events, contacts) = g.inspect(commands).map_err(Fault::new)?;
    Ok(
        json!({"version":1,"mission":g.mission().digest(),"tick":t,"before":before,
        "input":commands,"events":events,"contacts":contacts,"after":boundary(&g),"state":g.digest(),"trace":g.trace()}),
    )
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    expected: Mission,
    observed: Mission,
}
fn game(m: Mission, key: &str) -> Result<Game, Fault> {
    if serde_json::to_vec(&m).unwrap().len() > MAX_BYTES {
        return Err(Fault::at("input_limit", key));
    }
    Game::new(m).map_err(|e| Fault::at(e, key))
}

fn change(a: &Value, b: &Value, path: &mut String) -> Value {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => {
            for (k, v) in x {
                if v != &y[k] {
                    path.push('/');
                    path.push_str(k);
                    return change(v, &y[k], path);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                if x.get(i) != y.get(i) {
                    path.push('/');
                    path.push_str(&i.to_string());
                    return change(&a[i], &b[i], path);
                }
            }
        }
        _ => {}
    }
    json!({"path":path,"expected":a,"observed":b})
}
fn difference<T: PartialEq + Serialize>(tick: u32, a: T, b: T) -> Option<Value> {
    (a != b).then(|| {
        let mut d = change(&json!(a), &json!(b), &mut String::new());
        d["tick"] = json!(tick);
        d
    })
}

#[derive(Serialize, PartialEq)]
struct Party<'a> {
    game: &'a State,
    battle: &'a taktvale_action::hunt::State,
}
fn party(g: &Game) -> Party<'_> {
    Party {
        game: g.state(),
        battle: g.hunt().state(),
    }
}

fn compare(data: &[u8]) -> Result<(u8, Value), Fault> {
    let pair: Pair = decode(data, "invalid_mission_pair")?;
    let mut a = game(pair.expected, "expected")?;
    let mut b = game(pair.observed, "observed")?;
    let keys = [a.mission().digest(), b.mission().digest()];
    let content = difference(0, a.mission(), b.mission());
    let mut states = difference(0, party(&a), party(&b));
    let (mut inputs, mut events) = (None, None);
    let mut t = 0;
    while !a.finished() || !b.finished() {
        let x = (!a.finished()).then(|| a.scripted());
        let y = (!b.finished()).then(|| b.scripted());
        inputs = inputs.or_else(|| difference(t, x, y));
        let left = x.map(|c| a.step(c)).transpose().map_err(Fault::new)?;
        let right = y.map(|c| b.step(c)).transpose().map_err(Fault::new)?;
        events = events.or_else(|| difference(t, &left, &right));
        states = states.or_else(|| difference(t + 1, x.map(|_| party(&a)), y.map(|_| party(&b))));
        t += 1;
    }
    let final_states = [a.digest(), b.digest()];
    let identical = content.is_none()
        && inputs.is_none()
        && events.is_none()
        && states.is_none()
        && final_states[0] == final_states[1];
    Ok((
        if identical { 0 } else { 3 },
        json!({"version":1,"identical":identical,"missions":keys,
        "first":{"mission":content,"input":inputs,"party":states,"events":events},
        "final_states":final_states,"trace":[a.trace(),b.trace()]}),
    ))
}

pub fn execute(args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    match request(args, input) {
        Err(error) if error.code == "navigation_budget" => Ok((
            5,
            json!({"version":1,"error":error,"navigation_budget":NAV_BUDGET}),
        )),
        result => result,
    }
}
fn request(mut args: Vec<String>, input: impl Read) -> Result<(u8, Value), Fault> {
    if args.get(1).is_some_and(|s| s == "campaign") {
        return campaign::request(&args[2..], input);
    }
    if args.get(1).is_some_and(|s| s == "world") {
        return world::request(&args[2..], input);
    }
    let sample = args.last().is_some_and(|s| s == "--sample");
    if sample {
        args.pop();
    }
    let at = match &args[1..] {
        [s] if s == "brief" && !sample => {
            let brief = compose::example().map_err(Fault::new)?;
            return Ok((
                0,
                json!({"expedition_brief":brief,"brief_schema":brief_schema(),
                "max_brief_bytes":compose::MAX_BRIEF,"max_sheet_bytes":compose::MAX_BYTES}),
            ));
        }
        [s] if s == "compose" && !sample => return compile_guide(input),
        [s] if s == "schema" && !sample => {
            return Ok((
                0,
                json!({"version":1,"schema":schema(),"max_bytes":MAX_BYTES,"save_schema":save_schema(),"max_save_bytes":MAX_SAVE,
            "max_animal_steps":wilds::MAX_WORK,"hz":60,"units_per_metre":M,"navigation_budget":NAV_BUDGET,
            "map_units":"metres","runtime_units":"1/4096 metre","costs":["timber","stone"]}),
            ));
        }
        [s] if s == "sample" && !sample => {
            return Ok((
                0,
                json!({"mission":Mission::read(SAMPLE.as_bytes()).map_err(Fault::new)?}),
            ));
        }
        [s] if s == "compare" && !sample => {
            return compare(&crate::read_input(input, (MAX_BYTES * 2 + 4096) as u64)?);
        }
        [s, b, player] if !sample && s == "evade" => {
            let boundary = b.parse().map_err(|_| Fault::new("invalid_boundary"))?;
            let slot = player.parse().map_err(|_| Fault::new("invalid_slot"))?;
            let data = crate::read_input(input, MAX_SAVE as u64)?;
            let report = Save::read(&data)
                .and_then(|save| save.evade(boundary, slot))
                .map_err(Fault::new)?;
            return Ok((0, json!(report)));
        }
        [s, b] if !sample && (s == "explain" || s == "profile") => {
            let boundary = b
                .parse::<u32>()
                .map_err(|_| Fault::new("invalid_boundary"))?;
            let data = crate::read_input(input, MAX_SAVE as u64)?;
            let report = Save::read(&data)
                .and_then(|save| save.explain(boundary, s == "profile"))
                .map_err(Fault::new)?;
            return Ok((0, json!(report)));
        }
        [s] if s == "resume" && !sample => {
            let data = crate::read_input(input, MAX_SAVE as u64)?;
            let mut log = Save::read(&data)
                .and_then(|s| s.verify())
                .map_err(Fault::new)?;
            let start = log.game().state().tick;
            while !log.game().finished() {
                log.step(log.game().scripted()).map_err(Fault::new)?;
            }
            let mut report = log.game().report();
            report["restored"] = json!(start);
            return Ok((exit(log.game()), report));
        }
        [s] if s == "run" => None,
        [s, t] if s == "inspect" || s == "checkpoint" => Some((
            s.as_str(),
            t.parse::<u32>().map_err(|_| Fault::new("invalid_tick"))?,
        )),
        _ => return Err(Fault::new("usage")),
    };
    let bytes = if sample {
        SAMPLE.as_bytes().to_vec()
    } else {
        crate::read_input(input, MAX_BYTES as u64)?
    };
    let m: Mission = decode(&bytes, "invalid_mission")?;
    if let Some(("checkpoint", t)) = at {
        if t > m.ticks {
            return Err(Fault::new("invalid_tick"));
        }
        let mut log = Journal::new(m).map_err(Fault::new)?;
        for _ in 0..t {
            log.step(log.game().scripted()).map_err(Fault::new)?;
        }
        return Ok((0, json!({"save":log.save()})));
    }
    let mut g = game(m, "mission")?;
    if let Some((_, t)) = at {
        return Ok((0, inspect(g, t)?));
    }
    while !g.finished() {
        g.step(g.scripted()).map_err(Fault::new)?;
    }
    Ok((exit(&g), g.report()))
}
