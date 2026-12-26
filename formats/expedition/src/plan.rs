//! Optional Alder Reach plan. Keep the durable log and authored JSON independent.
use crate::{
    Result, identity,
    record::{Reader, hash_bytes},
};
use taktvale_action::camp::{
    Camp, History, Item, MAX_ACTIONS, Map, Plan, Recipes, Source, store::session,
};

pub const FORMAT: &str = "TVPLAN01";
pub(crate) const HEADER: usize = 128;
pub(crate) const SOURCE: usize = 16;
pub(crate) const MAX_PREFIX: usize = HEADER + 96 * SOURCE;
pub const MAX_PLAN: usize = MAX_PREFIX + MAX_ACTIONS * session::INPUT_BYTES;
const _: () = assert!(session::INPUT_BYTES == 24);

pub struct Loaded {
    pub plan: Plan,
    pub state: String,
    pub trace: String,
}

fn replay(plan: &Plan) -> Result<(String, String)> {
    let mut camp = Camp::new(plan.map.clone())?;
    let mut history = History::new(&camp);
    for &input in &plan.inputs {
        let reply = camp.apply(input);
        history.record(&camp, input, &reply)?;
    }
    Ok((camp.digest(), history.digest()))
}

/// Compile a checked, replayable common product. No view or network state is stored.
pub fn cook(plan: &Plan) -> Result<Vec<u8>> {
    let map = &plan.map;
    map.validate()?;
    if plan.inputs.len() > MAX_ACTIONS || !plan.inputs.iter().all(|v| v.valid()) {
        return Err("plan_inputs");
    }
    let (state, trace) = replay(plan)?;
    let mut out = Vec::with_capacity(
        HEADER + SOURCE * map.sources.len() + session::INPUT_BYTES * plan.inputs.len(),
    );
    out.extend(FORMAT.as_bytes());
    out.extend((plan.inputs.len() as u32).to_le_bytes());
    out.extend(hash_bytes(&state)?);
    out.extend(hash_bytes(&trace)?);
    out.extend(map.format.to_le_bytes());
    out.extend(map.rules.to_le_bytes());
    out.extend(map.content.to_le_bytes());
    for point in map.spawn {
        for axis in point {
            out.extend(axis.to_le_bytes());
        }
    }
    let r = &map.recipes;
    for cost in [r.board, r.axe, r.hearth, r.storehouse, r.cabin] {
        out.extend(cost);
    }
    out.extend([map.sources.len() as u8, 0, 0]);
    for s in &map.sources {
        out.extend(s.id.to_le_bytes());
        for axis in s.at {
            out.extend(axis.to_le_bytes());
        }
        let tag = match s.item {
            Item::Timber => 1,
            Item::Stone => 2,
            Item::Fruit => 3,
            _ => return Err("invalid_source"),
        };
        out.extend([tag, s.capacity, 0, 0]);
        out.extend(s.period.to_le_bytes());
    }
    for &op in &plan.inputs {
        out.extend(session::encode_input(op).map_err(|_| "invalid_operation")?);
    }
    if &open(&out, &identity(&out))?.plan != plan {
        return Err("plan_roundtrip");
    }
    Ok(out)
}

pub fn open(bytes: &[u8], expected: &str) -> Result<Loaded> {
    if !(HEADER..=MAX_PLAN).contains(&bytes.len()) {
        return Err("plan_size");
    }
    if hash_bytes(expected)? != *blake3::hash(bytes).as_bytes() {
        return Err("plan_digest");
    }
    let mut r = Reader(bytes);
    if r.take(8)? != FORMAT.as_bytes() {
        return Err("plan_version");
    }
    let count = r.number()? as usize;
    let state_id = r.array::<32>()?;
    let trace_id = r.array::<32>()?;
    let format = r.word()?;
    let rules = r.word()?;
    let content = r.number()?;
    let mut spawn = [[0; 2]; 4];
    for point in &mut spawn {
        *point = [r.word()?, r.word()?];
    }
    let recipes = Recipes {
        board: r.array()?,
        axe: r.array()?,
        hearth: r.array()?,
        storehouse: r.array()?,
        cabin: r.array()?,
    };
    let n = r.byte()? as usize;
    if r.word()? != 0
        || n > 96
        || count > MAX_ACTIONS
        || n * SOURCE + count * session::INPUT_BYTES != r.0.len()
    {
        return Err("plan_layout");
    }
    let mut sources = Vec::with_capacity(n);
    for _ in 0..n {
        let id = r.number()?;
        let at = [r.word()?, r.word()?];
        let item = match r.byte()? {
            1 => Item::Timber,
            2 => Item::Stone,
            3 => Item::Fruit,
            _ => return Err("invalid_source"),
        };
        let capacity = r.byte()?;
        if r.word()? != 0 {
            return Err("plan_padding");
        }
        sources.push(Source {
            id,
            at,
            item,
            capacity,
            period: r.number()?,
        });
    }
    let map = Map {
        format,
        rules,
        content,
        spawn,
        sources,
        recipes,
    };
    map.validate()?;
    let inputs =
        r.0.as_chunks::<{ session::INPUT_BYTES }>()
            .0
            .iter()
            .map(|row| session::decode_input(row).map_err(|_| "invalid_operation"))
            .collect::<Result<Vec<_>>>()?;
    let plan = Plan { map, inputs };
    let (state, trace) = replay(&plan)?;
    if state_id != hash_bytes(&state)? || trace_id != hash_bytes(&trace)? {
        return Err("plan_replay");
    }
    Ok(Loaded { plan, state, trace })
}
