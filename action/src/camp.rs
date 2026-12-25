//! Authoritative operations for a small settlement with persistent player identities.
pub mod brief;
mod economy;
pub use economy::Ledger;
mod order;
pub use order::Progress;
mod regions;
#[cfg(taktvale_suite)]
pub mod store;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

/// The input and reply trace shared by plan replay and durable prefix verification.
pub struct History(Sha256);

impl History {
    pub fn new(camp: &Camp) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"TV-camp-1");
        hash.update(camp.map().digest());
        Self(hash)
    }

    pub fn record(&mut self, camp: &Camp, input: Input, reply: &Reply) -> Result<(), &'static str> {
        if !camp.ledger().balanced {
            return Err("unbalanced_stock");
        }
        self.0.update(serde_json::to_vec(&(input, reply)).unwrap());
        Ok(())
    }

    pub fn digest(&self) -> String {
        format!("{:x}", self.0.clone().finalize())
    }
}
pub const SAMPLE: &str = include_str!("../examples/alder-reach.json");
pub const MAX_BYTES: usize = 131072;
pub const MAX_ACTIONS: usize = 2048;
pub const HISTORY: usize = 1024;
pub const LEAD: u32 = 32;
pub const SIDE: u16 = 256;
pub const REACH: u16 = 8;
pub const PACK: u8 = 32;
pub const STORAGE: u8 = 96;
pub const FIRST_BUILDING: u32 = 10000;
pub const MAX_BUILDINGS: usize = 64;
pub const MAX_ADVANCE: u32 = 108000;
pub const MAX_CLOCK: u64 = 1_000_000_000_000;

pub type Cell = [u16; 2];
pub type Stock = [u8; 5];
pub type Totals = [u64; 5];
pub type Id = u32;

pub fn chunk([x, z]: Cell) -> u8 {
    ((x / SIDE) + 2 * (z / SIDE)) as u8
}
fn inside(at: Cell) -> bool {
    at.into_iter().all(|x| x < 2 * SIDE)
}
pub fn near(a: Cell, b: Cell) -> bool {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(y)).pow(2))
        .sum::<u64>()
        <= u64::from(REACH).pow(2)
}
fn seat(player: Id) -> Option<usize> {
    (1..=4).contains(&player).then(|| (player - 1) as usize)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    Timber,
    Stone,
    Fruit,
    Board,
    Axe,
}
pub const ITEMS: [Item; 5] = [
    Item::Timber,
    Item::Stone,
    Item::Fruit,
    Item::Board,
    Item::Axe,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Structure {
    Hearth,
    Storehouse,
    Cabin,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipes {
    pub board: Stock,
    pub axe: Stock,
    pub hearth: Stock,
    pub storehouse: Stock,
    pub cabin: Stock,
}
impl Recipes {
    pub fn building(&self, kind: Structure) -> Stock {
        match kind {
            Structure::Hearth => self.hearth,
            Structure::Storehouse => self.storehouse,
            Structure::Cabin => self.cabin,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: Id,
    pub at: Cell,
    pub item: Item,
    pub capacity: u8,
    pub period: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub format: u16,
    pub rules: u16,
    pub content: u32,
    pub spawn: [Cell; 4],
    pub sources: Vec<Source>,
    pub recipes: Recipes,
}
impl Map {
    pub fn read(data: &[u8]) -> Result<Self, &'static str> {
        if data.len() > MAX_BYTES {
            return Err("input_limit");
        }
        let map: Self = serde_json::from_slice(data).map_err(|_| "invalid_map")?;
        map.validate()?;
        Ok(map)
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.format != 1 || self.rules != 1 || self.content == 0 {
            return Err("camp_version");
        }
        if !self.spawn.iter().copied().all(inside) || self.sources.len() > 96 {
            return Err("invalid_map");
        }
        for (index, s) in self.sources.iter().enumerate() {
            if !(100..FIRST_BUILDING).contains(&s.id)
                || !inside(s.at)
                || !(1..=32).contains(&s.capacity)
                || !(1..=MAX_ADVANCE).contains(&s.period)
                || !matches!(s.item, Item::Timber | Item::Stone | Item::Fruit)
                || self.sources[..index]
                    .iter()
                    .any(|other| s.at == other.at || s.id == other.id)
            {
                return Err("invalid_source");
            }
        }
        let r = &self.recipes;
        for cost in [r.board, r.axe, r.hearth, r.storehouse, r.cabin] {
            if !(1..=u16::from(PACK)).contains(&weight(cost)) {
                return Err("invalid_recipe");
            }
        }
        if r.board[3] != 0 || r.board[4] != 0 || r.axe[4] != 0 {
            return Err("invalid_recipe");
        }
        Ok(())
    }
    pub fn digest(&self) -> String {
        digest(self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Key(pub Id, pub u32, pub u32);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Task {
    Walk([i8; 2]),
    Gather(Id),
    Craft(Item),
    Build { kind: Structure, at: Cell },
    Give { to: Id, item: Item, count: u8 },
    Take { from: Id, item: Item, count: u8 },
    Eat,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: Key,
    pub task: Task,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Active,
    Low,
    Sleep,
    Unloaded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Issue(Request),
    Advance(u32),
    Set { chunk: u8, mode: Mode },
    Ack(Key),
    Renew { player: Id, generation: u32 },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub map: Map,
    pub inputs: Vec<Input>,
}
impl Plan {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("input_limit");
        }
        let plan: Self = serde_json::from_slice(bytes).map_err(|_| "invalid_camp")?;
        plan.map.validate()?;
        if plan.inputs.len() > MAX_ACTIONS {
            return Err("camp_limit");
        }
        if !plan.inputs.iter().all(Input::valid) {
            return Err("invalid_operation");
        }
        Ok(plan)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Bounds,
    Range,
    Occupied,
    UnknownTarget,
    Depleted,
    Full,
    Missing,
    Invalid,
    Limit,
    Rested,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Moved,
    Harvested {
        source: Id,
        item: Item,
        count: u8,
    },
    Crafted(Item),
    Built(Id),
    Transferred {
        from: Id,
        to: Id,
        item: Item,
        count: u8,
    },
    Ate,
    Refused(Refusal),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub request: Request,
    pub tick: u64,
    pub from: Cell,
    pub to: Cell,
    pub effect: Effect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Committed,
    Cached,
    Held,
    Deferred,
    Backpressure,
    Conflict,
    Resync,
    Invalid,
    Busy,
    Updated,
    Acknowledged,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub tick: u64,
    pub chunk: u8,
    pub from: Mode,
    pub to: Mode,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub status: Status,
    pub receipts: Vec<Receipt>,
    pub changes: Vec<Transition>,
}
impl Reply {
    fn new(status: Status) -> Self {
        Self {
            status,
            receipts: Vec::new(),
            changes: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Player {
    pub id: Id,
    pub at: Cell,
    pub pack: Stock,
    pub energy: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Building {
    pub id: Id,
    pub at: Cell,
    pub kind: Structure,
    pub stock: Stock,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub source: Source,
    pub remaining: u8,
    pub elapsed: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub mode: Mode,
    pub processed: u64,
    pub resumed: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    generation: u32,
    highest: u32,
    acknowledged: u32,
    waiting: Vec<Request>,
    history: VecDeque<Receipt>,
}
impl Account {
    fn new(generation: u32) -> Self {
        Self {
            generation,
            highest: 0,
            acknowledged: 0,
            waiting: Vec::new(),
            history: VecDeque::new(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Camp {
    map: Map,
    tick: u64,
    zones: [Region; 4],
    players: [Player; 4],
    nodes: Vec<Node>,
    buildings: Vec<Building>,
    created: Totals,
    spent: Totals,
    accounts: [Account; 4],
}

fn digest(v: &impl Serialize) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(v).unwrap()))
}
pub fn weight(stock: Stock) -> u16 {
    stock.into_iter().map(u16::from).sum()
}

impl Camp {
    pub fn new(map: Map) -> Result<Self, &'static str> {
        map.validate()?;
        let mut created = [0; 5];
        let nodes = map
            .sources
            .iter()
            .map(|&source| {
                created[source.item as usize] += u64::from(source.capacity);
                Node {
                    source,
                    remaining: source.capacity,
                    elapsed: 0,
                }
            })
            .collect();
        let players = std::array::from_fn(|i| Player {
            id: i as Id + 1,
            at: map.spawn[i],
            pack: [0; 5],
            energy: 100,
        });
        Ok(Self {
            map,
            players,
            nodes,
            buildings: vec![],
            tick: 0,
            zones: [Region::default(); 4],
            created,
            spent: [0; 5],
            accounts: std::array::from_fn(|_| Account::new(1)),
        })
    }
    pub fn map(&self) -> &Map {
        &self.map
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn regions(&self) -> &[Region; 4] {
        &self.zones
    }
    pub fn players(&self) -> &[Player; 4] {
        &self.players
    }
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
    pub fn buildings(&self) -> &[Building] {
        &self.buildings
    }
    pub fn digest(&self) -> String {
        digest(self)
    }
    pub fn apply(&mut self, input: Input) -> Reply {
        if !input.valid() {
            return Reply::new(Status::Invalid);
        }
        match input {
            Input::Issue(r) => self.issue(r),
            Input::Ack(key) => self.ack(key),
            Input::Renew { player, generation } => self.renew(player, generation),
            Input::Set { chunk, mode } => self.set_mode(chunk, mode),
            Input::Advance(n) => self.advance(n),
        }
    }
}

impl Input {
    pub fn valid(&self) -> bool {
        let key = |Key(id, g, n): Key| seat(id).is_some() && g > 0 && n > 0;
        match *self {
            Self::Issue(r) => {
                key(r.id)
                    && match r.task {
                        Task::Walk(d) => d.into_iter().all(|x| x.unsigned_abs() <= 8),
                        Task::Build { at, .. } => inside(at),
                        Task::Give { to, .. } => to != 0,
                        Task::Take { from, .. } => from != 0,
                        Task::Gather(id) => id != 0,
                        _ => true,
                    }
            }
            Self::Advance(n) => (1..=MAX_ADVANCE).contains(&n),
            Self::Set { chunk, .. } => chunk < 4,
            Self::Ack(id) => key(id),
            Self::Renew { player, generation } => seat(player).is_some() && generation != 0,
        }
    }
}
impl Camp {
    pub fn view(&self) -> serde_json::Value {
        let ownership = self.players.map(|p| chunk(p.at));
        let waiting = self.accounts.each_ref().map(|a| &a.waiting);
        serde_json::json!({"version":1,"map":self.map.digest(),"state":self.digest(),"tick":self.tick,
            "regions":self.zones,"players":self.players,"player_chunks":ownership,"nodes":self.nodes,"buildings":self.buildings,
            "orders":self.progress(),"waiting":waiting,"ledger":self.ledger()})
    }
}
