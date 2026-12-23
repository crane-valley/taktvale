//! Compile short building instructions into the ordinary settlement input stream.
use super::*;
use std::collections::BTreeMap;
mod work;

pub const EXAMPLE: &str = include_str!("../../examples/hearthstead.json");
pub const MAX_STEPS: usize = 256;
pub const MAX_NAME: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    version: u16,
    #[serde(default = "base_map")]
    map: Map,
    steps: Vec<Step>,
}

fn base_map() -> Map {
    Plan::read(SAMPLE.as_bytes())
        .expect("Embedded settlement")
        .map
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Target {
    Seat(Id),
    Store(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Stock {
        player: Id,
        item: Item,
        count: u8,
    },
    Walk {
        player: Id,
        to: Cell,
    },
    Build {
        player: Id,
        kind: Structure,
        name: String,
        at: Cell,
    },
    Give {
        player: Id,
        to: Target,
        item: Item,
        count: u8,
    },
    Take {
        player: Id,
        from: String,
        item: Item,
        count: u8,
    },
    Order {
        player: Id,
        task: Task,
    },
    Advance(u32),
}

fn label(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

impl Step {
    fn player(&self) -> Option<Id> {
        match self {
            Self::Stock { player, .. }
            | Self::Walk { player, .. }
            | Self::Build { player, .. }
            | Self::Give { player, .. }
            | Self::Take { player, .. }
            | Self::Order { player, .. } => Some(*player),
            Self::Advance(_) => None,
        }
    }

    fn valid(&self) -> bool {
        if self.player().is_some_and(|id| seat(id).is_none()) {
            return false;
        }
        let amount = |n: &u8| (1..=PACK).contains(n);
        match self {
            Self::Stock { count, .. } => amount(count),
            Self::Walk { to, .. } => inside(*to),
            Self::Build { name, at, .. } => label(name) && inside(*at),
            Self::Give { to, count, .. } => {
                amount(count)
                    && match to {
                        Target::Seat(id) => seat(*id).is_some(),
                        Target::Store(name) => label(name),
                    }
            }
            Self::Take { from, count, .. } => amount(count) && label(from),
            Self::Order { player, task } => Input::Issue(Request {
                id: Key(*player, 1, 1),
                task: *task,
            })
            .valid(),
            Self::Advance(n) => Input::Advance(*n).valid(),
        }
    }
}

/// A step can already be satisfied. In that case both boundaries coincide.
#[derive(Debug, Serialize)]
pub struct Span {
    pub first: usize,
    pub end: usize,
    pub tick: u64,
}

#[derive(Debug, Serialize)]
pub struct Product {
    pub plan: Plan,
    pub spans: Vec<Span>,
    pub names: BTreeMap<String, Id>,
    pub state: String,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub step: usize,
    pub boundary: usize,
    pub tick: u64,
    pub player: Option<Player>,
    pub cause: Cause,
}

#[derive(Debug, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Cause {
    NameTaken {
        name: String,
    },
    UnknownStore {
        name: String,
    },
    Unavailable {
        item: Item,
        needed: u8,
        held: u8,
    },
    Refused {
        task: Task,
        reason: Refusal,
        #[serde(skip_serializing_if = "Option::is_none")]
        missing: Option<Stock>,
    },
    InputLimit,
    ReplayMismatch,
}

impl Brief {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("input_limit");
        }
        let brief: Self = serde_json::from_slice(bytes).map_err(|_| "invalid_camp_brief")?;
        if brief.version != 1 {
            return Err("brief_version");
        }
        brief.map.validate()?;
        if brief.steps.is_empty() || brief.steps.len() > MAX_STEPS {
            return Err("step_limit");
        }
        if !brief.steps.iter().all(Step::valid) {
            return Err("invalid_step");
        }
        Ok(brief)
    }
}
