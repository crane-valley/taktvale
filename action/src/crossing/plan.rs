//! Authored inputs shared by the offline, player-host and dedicated trials.
use super::*;
use crate::navigation::{Budget, TILE_SIZE, TileId, TileSeed};
use std::collections::BTreeSet;

pub const SAMPLE: &str = include_str!("../../examples/timber-crossing.json");
pub const HEARTH: &str = include_str!("../../examples/crossing-hearth.json");
pub const FROSTBANK: &str = include_str!("../../examples/frostbank-relay.json");
pub const CEDAR: &str = include_str!("../../examples/cedar-run.json");
pub const MAX_TICKS: u32 = 4096;
pub const MAX_BYTES: usize = 128 << 10;
pub const MAX_ORDERS: usize = 512;
pub(super) const MAX_RUN: u32 = 128;
pub const MAX_PAIR_BYTES: usize = MAX_BYTES * 2 + 4096;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Action {
    #[default]
    Wait,
    West,
    East,
    North,
    South,
    Fell,
    Build,
    Tend,
    Haul,
}

impl Action {
    pub(super) const ALL: [Self; 9] = {
        use Action::*;
        [Wait, West, East, North, South, Fell, Build, Tend, Haul]
    };

    pub fn one_shot(self) -> bool {
        matches!(self, Self::Fell | Self::Build | Self::Tend | Self::Haul)
    }

    pub(super) fn decode(value: u8) -> io::Result<Self> {
        Self::ALL
            .get(value as usize)
            .copied()
            .ok_or_else(|| invalid("Unknown crossing command"))
    }
}

fn one() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Order {
    pub seat: u8,
    pub tick: u32,
    pub action: Action,
    #[serde(default = "one")]
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    version: u16,
    world: u64,
    ticks: u32,
    origin: TileId,
    extent: [u8; 2],
    pub players: [Point; 4],
    pub start: Point,
    pub goal: Point,
    pub budget: Budget,
    pub tree: Solid,
    pub log: Solid,
    pub shelter: Solid,
    pub timber: u16,
    pub cost: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub survival: Option<Survival>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hauling: Option<Hauling>,
    orders: Vec<Order>,
}

pub struct Mission {
    pub(super) plan: Plan,
    pub(super) floor: Solid,
    pub(super) layout: Vec<TileSeed>,
    pub(super) turns: Vec<[Action; 4]>,
    pub(super) id: [u8; 32],
}

fn rectangle(min: TileId, extent: [u8; 2]) -> io::Result<(Solid, Vec<TileSeed>)> {
    let [w, h] = extent.map(i64::from);
    let limit = space3::LIMIT / TILE_SIZE;
    if !(1..=8).contains(&w)
        || !(1..=8).contains(&h)
        || !(-limit..limit - w).contains(&min.x)
        || !(-limit..limit - h).contains(&min.z)
    {
        return Err(invalid("Invalid crossing tile rectangle"));
    }
    let floor = Solid {
        id: 1,
        min: [min.x * TILE_SIZE, -METRE, min.z * TILE_SIZE],
        max: [(min.x + w) * TILE_SIZE, 0, (min.z + h) * TILE_SIZE],
    };
    let mut layout = vec![];
    for x in min.x..min.x + w {
        for z in min.z..min.z + h {
            layout.push(TileSeed {
                id: TileId { x, z },
                cells: u64::MAX,
                east: u64::MAX,
                south: u64::MAX,
            });
        }
    }
    Ok((floor, layout))
}

fn schedule(ticks: u32, orders: &[Order]) -> io::Result<Vec<[Action; 4]>> {
    let mut turns = vec![[Action::Wait; 4]; ticks as usize];
    let mut seen = BTreeSet::new();
    for o in orders {
        let end = o
            .tick
            .checked_add(o.count)
            .ok_or_else(|| invalid("Order overflow"))?;
        if !(1..=4).contains(&o.seat)
            || !(1..=MAX_RUN).contains(&o.count)
            || end > ticks
            || o.count != 1 && o.action.one_shot()
        {
            return Err(invalid("Invalid order interval or seat"));
        }
        for tick in o.tick..end {
            if !seen.insert((tick, o.seat)) {
                return Err(invalid("Duplicate crossing command ID"));
            }
            turns[tick as usize][usize::from(o.seat - 1)] = o.action;
        }
    }
    Ok(turns)
}

impl Mission {
    pub fn read(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_BYTES || bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{')
        {
            return Err(invalid("Expected a bounded JSON crossing plan"));
        }
        let plan: Plan = serde_json::from_slice(bytes)?;
        Self::validate(plan, serde_json::from_slice(bytes)?)
    }

    pub fn pair(bytes: &[u8]) -> io::Result<(Self, Self)> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Pair {
            expected: Plan,
            observed: Plan,
        }
        if bytes.len() > MAX_PAIR_BYTES {
            return Err(invalid("Crossing comparison too large"));
        }
        let Pair { expected, observed } = serde_json::from_slice(bytes)?;
        let mut raw: serde_json::Value = serde_json::from_slice(bytes)?;
        let map = raw
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a crossing pair object"))?;
        let a = Self::validate(
            expected,
            map.remove("expected")
                .ok_or_else(|| invalid("Missing expected crossing"))?,
        )?;
        let b = Self::validate(
            observed,
            map.remove("observed")
                .ok_or_else(|| invalid("Missing observed crossing"))?,
        )?;
        Ok((a, b))
    }

    pub(super) fn validate(mut plan: Plan, mut raw: serde_json::Value) -> io::Result<Self> {
        // Serde also accepts struct fields supplied as positional arrays.
        let orders = raw
            .get_mut("orders")
            .and_then(|v| v.as_array_mut())
            .ok_or_else(|| invalid("Expected crossing orders"))?;
        for order in orders {
            if let Some(map) = order.as_object_mut() {
                map.entry("count").or_insert(serde_json::json!(1));
            }
        }
        if serde_json::to_value(&plan)? != raw {
            return Err(invalid("Expected named crossing fields"));
        }
        if plan.version != VERSION
            || plan.orders.len() > MAX_ORDERS
            || !(1..=MAX_TICKS).contains(&plan.ticks)
            || plan.timber == 0
            || plan.cost == 0
        {
            return Err(invalid("Unsupported crossing plan or limits"));
        }
        plan.orders.sort_by_key(|o| (o.tick, o.seat));
        let turns = schedule(plan.ticks, &plan.orders)?;
        let (floor, layout) = rectangle(plan.origin, plan.extent)?;
        let mut ids = BTreeSet::from([floor.id]);
        for item in [plan.tree, plan.log, plan.shelter] {
            if !ids.insert(item.id)
                || item.min[1] != 0
                || [0, 2]
                    .into_iter()
                    .any(|i| item.min[i] < floor.min[i] || item.max[i] > floor.max[i])
            {
                return Err(invalid(
                    "Expected distinct ground objects inside the crossing",
                ));
            }
        }
        let combined = Space::new(vec![floor, plan.tree, plan.log, plan.shelter])
            .map_err(|_| invalid("Invalid crossing box"))?;
        if let Some(rule) = plan.survival {
            rule.validate(plan.ticks, floor, &combined)?;
        } else if plan.orders.iter().any(|o| o.action == Action::Tend) {
            return Err(invalid("Tend requires crossing survival rules"));
        }
        if let Some(rule) = plan.hauling {
            rule.validate(floor, &combined)?;
        } else if plan.orders.iter().any(|o| o.action == Action::Haul) {
            return Err(invalid("Haul requires a crossing depot"));
        }
        if (0..3)
            .all(|i| plan.shelter.min[i] < plan.log.max[i] && plan.log.min[i] < plan.shelter.max[i])
        {
            return Err(invalid("Shelter overlaps the fallen log"));
        }
        let id = Sha256::digest(serde_json::to_vec(&plan)?).into();
        let data = Self {
            plan,
            floor,
            layout,
            turns,
            id,
        };
        Game::new(&data)?;
        Ok(data)
    }

    pub(super) fn validate_inputs(&self, inputs: [Action; 4]) -> io::Result<()> {
        if self.plan.survival.is_none() && inputs.contains(&Action::Tend) {
            return Err(invalid("Tend requires crossing survival rules"));
        }
        if self.plan.hauling.is_none() && inputs.contains(&Action::Haul) {
            return Err(invalid("Haul requires a crossing depot"));
        }
        Ok(())
    }

    pub fn hauling(&self) -> Option<Hauling> {
        self.plan.hauling
    }
    pub fn survival(&self) -> Option<Survival> {
        self.plan.survival
    }
    pub fn ticks(&self) -> u32 {
        self.plan.ticks
    }
    pub fn identity(&self) -> [u8; 32] {
        self.id
    }
    pub(super) fn initial(&self) -> io::Result<Nav> {
        Nav::new(
            navigation::Revision {
                world: self.plan.world,
                revision: 0,
            },
            0,
            &self.layout,
            &[self.floor, self.plan.tree],
        )
        .map_err(|_| invalid("Invalid crossing geometry"))
    }
    pub(super) fn contains(&self, p: Point) -> bool {
        p[1] == 0
            && [0, 2]
                .into_iter()
                .all(|i| (self.floor.min[i]..self.floor.max[i]).contains(&p[i]))
    }
}
