use super::{Hash, codec, invalid, io};
use crate::camp::*;

pub(super) const MAX_INPUTS: u64 = 1 << 38;

#[derive(Deserialize)]
#[serde(remote = "Camp", deny_unknown_fields)]
struct Snapshot {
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
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receiver {
    generation: u32,
    through: u32,
    total: u64,
    digest: Hash,
}
impl Receiver {
    fn new() -> Self {
        Self {
            generation: 1,
            through: 0,
            total: 0,
            digest: [0; 32],
        }
    }
    fn matches(&self, a: &Account) -> bool {
        self.generation == a.generation
            && self.through >= a.acknowledged
            && self.through <= a.highest
            && self.through - a.acknowledged <= 1
            && self.total >= u64::from(self.through)
            && self.total <= MAX_INPUTS
            && (self.generation > 1 || self.total == u64::from(self.through))
            && (self.total != 0 || self.digest == [0; 32])
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Image {
    #[serde(deserialize_with = "Snapshot::deserialize")]
    pub camp: Camp,
    pub cursor: u64,
    pub prefix: Hash,
    pub receivers: [Receiver; 4],
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Event {
    Input(Input),
    Deliver(Key),
    Freight(super::freight::Exchange),
}
impl Image {
    pub fn seed(map: &Map) -> io::Result<Hash> {
        codec::extend(*b"Taktvale settlement plan seed 02", map)
    }
    pub fn start(map: Map) -> io::Result<Self> {
        let prefix = Self::seed(&map)?;
        let camp = Camp::new(map).map_err(invalid)?;
        Ok(Self {
            camp,
            cursor: 0,
            prefix,
            receivers: [Receiver::new(); 4],
        })
    }
    pub fn delivered(&self) -> impl Iterator<Item = Receipt> + '_ {
        self.camp
            .progress()
            .into_iter()
            .zip(&self.receivers)
            .filter_map(|(account, inbox)| {
                account.next_notification.filter(|r| {
                    r.request.id == Key(account.player, inbox.generation, inbox.through)
                })
            })
    }
    pub fn delivery(&self, input: Input) -> Option<Key> {
        let Input::Ack(k) = input else {
            return None;
        };
        let i = seat(k.0)?;
        let a = &self.camp.accounts[i];
        (a.generation == k.1
            && a.acknowledged.checked_add(1) == Some(k.2)
            && k.2 <= a.highest
            && self.receivers[i].through < k.2)
            .then_some(k)
    }
    pub fn apply(&mut self, e: Event) -> io::Result<Reply> {
        if self.cursor >= MAX_INPUTS {
            return Err(invalid("Settlement input limit reached"));
        }
        match e {
            Event::Input(input) => {
                if !input.valid() || self.delivery(input).is_some() {
                    return Err(invalid("Invalid input or missing notification"));
                }
                let result = self.camp.apply(input);
                if let Input::Renew { player, .. } = input
                    && result.status == Status::Updated
                {
                    let i = seat(player).unwrap();
                    self.receivers[i].generation = self.camp.accounts[i].generation;
                    self.receivers[i].through = 0;
                }
                self.prefix = codec::extend(self.prefix, &input)?;
                self.cursor += 1;
                Ok(result)
            }
            Event::Freight(bill) => {
                bill.apply(&mut self.camp).map_err(invalid)?;
                self.prefix = codec::extend(self.prefix, &e)?;
                self.cursor += 1;
                Ok(Reply::new(Status::Updated))
            }
            Event::Deliver(k) => {
                if self.delivery(Input::Ack(k)) != Some(k) {
                    return Err(invalid("Out of order delivery"));
                }
                let r = self
                    .camp
                    .lookup(k)
                    .ok_or_else(|| invalid("Missing receipt"))?;
                let inbox = &mut self.receivers[seat(k.0).unwrap()];
                inbox.digest = codec::extend(inbox.digest, &r)?;
                inbox.total += 1;
                inbox.through = k.2;
                Ok(Reply {
                    status: Status::Updated,
                    receipts: vec![r],
                    changes: vec![],
                })
            }
        }
    }
    pub fn validate(&self, revision: u64) -> io::Result<()> {
        let c = &self.camp;
        c.map.validate().map_err(invalid)?;
        if self.cursor > MAX_INPUTS
            || c.tick > MAX_CLOCK
            || c.nodes.len() != c.map.sources.len()
            || c.buildings.len() > MAX_BUILDINGS
            || c.created
                .iter()
                .chain(&c.spent)
                .any(|&n| n > 100 * MAX_CLOCK)
        {
            return Err(invalid("Invalid settlement counters"));
        }
        for (n, s) in c.nodes.iter().zip(&c.map.sources) {
            if n.source != *s
                || n.remaining > s.capacity
                || n.elapsed >= s.period
                || (n.remaining == s.capacity && n.elapsed != 0)
            {
                return Err(invalid("Invalid settlement node"));
            }
        }
        for (i, b) in c.buildings.iter().enumerate() {
            if b.id != FIRST_BUILDING + i as Id
                || !inside(b.at)
                || weight(b.stock) > u16::from(STORAGE)
                || (b.kind != Structure::Storehouse && b.stock != [0; 5])
                || c.nodes.iter().any(|n| n.source.at == b.at)
                || c.buildings[..i].iter().any(|a| a.at == b.at)
            {
                return Err(invalid("Invalid settlement building"));
            }
        }
        if !c.ledger().balanced {
            return Err(invalid("Unbalanced settlement stock"));
        }
        for r in c.zones {
            if r.resumed > r.processed
                || r.processed > c.tick
                || (r.mode == Mode::Active && r.processed != c.tick)
                || (r.mode == Mode::Low && c.tick - r.processed >= 6)
            {
                return Err(invalid("Invalid settlement clock"));
            }
        }
        let mut deliveries = 0;
        let mut issued = 0;
        for (i, a) in c.accounts.iter().enumerate() {
            let p = c.players[i];
            if p.id != i as Id + 1
                || !inside(p.at)
                || p.energy > 100
                || weight(p.pack) > u16::from(PACK)
                || c.zones[chunk(p.at) as usize].mode != Mode::Active
            {
                return Err(invalid("Invalid settlement player"));
            }
            if !self.receivers[i].matches(a) || !account(c, a, p) {
                return Err(invalid("Invalid settlement history"));
            }
            let received = self.receivers[i].total;
            deliveries += received;
            issued += received
                + u64::from(a.highest - self.receivers[i].through)
                + a.waiting.len() as u64;
        }
        if deliveries + self.cursor != revision || issued > self.cursor {
            return Err(invalid("Invalid settlement ordinal"));
        }
        Ok(())
    }
}

fn account(c: &Camp, a: &Account, p: Player) -> bool {
    if a.generation == 0
        || a.acknowledged > a.highest
        || a.highest - a.acknowledged > HISTORY as u32
        || a.history.len() != (a.highest as usize).min(HISTORY)
        || a.waiting.len() > LEAD as usize + 1
    {
        return false;
    }
    let valid = |r: Request| r.id.0 == p.id && r.id.1 == a.generation && Input::Issue(r).valid();
    let mut previous = a.highest;
    for &r in &a.waiting {
        if !valid(r) || r.id.2 <= previous || r.id.2 - a.highest > LEAD + 1 {
            return false;
        }
        previous = r.id.2;
    }
    let mut tick = c.tick;
    let mut at = p.at;
    for (k, r) in a.history.iter().rev().enumerate() {
        if !valid(r.request)
            || r.request.id.2 != a.highest - k as u32
            || r.tick > tick
            || r.to != at
            || !inside(r.from)
            || !effect(c, *r)
        {
            return false;
        }
        tick = r.tick;
        at = r.from;
    }
    a.generation != 1 || a.highest > HISTORY as u32 || at == c.map.spawn[(p.id - 1) as usize]
}

fn effect(c: &Camp, r: Receipt) -> bool {
    let player = r.request.id.0;
    if r.from != r.to && r.effect != Effect::Moved {
        return false;
    }
    let storage = |id| {
        c.buildings
            .iter()
            .any(|b| b.id == id && b.kind == Structure::Storehouse)
    };
    match (r.request.task, r.effect) {
        (_, Effect::Refused(_)) => true,
        (Task::Walk([x, z]), Effect::Moved) => {
            r.from != r.to
                && r.from[0].checked_add_signed(i16::from(x)) == Some(r.to[0])
                && r.from[1].checked_add_signed(i16::from(z)) == Some(r.to[1])
        }
        (
            Task::Gather(id),
            Effect::Harvested {
                source,
                item,
                count,
            },
        ) => {
            id == source
                && (1..=2).contains(&count)
                && c.map
                    .sources
                    .iter()
                    .any(|s| s.id == source && s.item == item && near(s.at, r.from))
        }
        (Task::Craft(a), Effect::Crafted(b)) => a == b && matches!(b, Item::Board | Item::Axe),
        (Task::Build { kind, at }, Effect::Built(id)) => {
            near(at, r.from)
                && c.buildings
                    .iter()
                    .any(|b| b.id == id && b.kind == kind && b.at == at)
        }
        (Task::Eat, Effect::Ate) => true,
        (
            Task::Give { to, item, count },
            Effect::Transferred {
                from,
                to: d,
                item: k,
                count: n,
            },
        ) => {
            from == player
                && to != player
                && (seat(to).is_some() || storage(to))
                && (to, item, count) == (d, k, n)
                && count != 0
        }
        (
            Task::Take { from, item, count },
            Effect::Transferred {
                from: s,
                to,
                item: k,
                count: n,
            },
        ) => to == player && storage(from) && (from, item, count) == (s, k, n) && count != 0,
        _ => false,
    }
}
