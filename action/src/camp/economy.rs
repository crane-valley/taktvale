use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Ledger {
    pub created: Totals,
    pub spent: Totals,
    pub available: Totals,
    pub balanced: bool,
}

fn debit(pack: &mut Stock, cost: Stock) -> Result<(), Refusal> {
    if pack.iter().zip(cost).any(|(a, b)| *a < b) {
        return Err(Refusal::Missing);
    }
    for (a, b) in pack.iter_mut().zip(cost) {
        *a -= b;
    }
    Ok(())
}

fn destination([x, z]: Cell, [dx, dz]: [i8; 2]) -> Result<Cell, Refusal> {
    if (dx == 0 && dz == 0) || dx.unsigned_abs() > 8 || dz.unsigned_abs() > 8 {
        return Err(Refusal::Invalid);
    }
    let axis = |v: u16, delta: i8| {
        v.checked_add_signed(i16::from(delta))
            .ok_or(Refusal::Bounds)
    };
    let at = [axis(x, dx)?, axis(z, dz)?];
    if !inside(at) {
        return Err(Refusal::Bounds);
    }
    Ok(at)
}

impl Node {
    pub(super) fn yield_for(&self, player: Player) -> u8 {
        let bonus = player.energy > 0
            && self.source.item != Item::Fruit
            && player.pack[Item::Axe as usize] != 0;
        self.remaining.min(1 + u8::from(bonus))
    }
}

impl Camp {
    pub fn ledger(&self) -> Ledger {
        let mut available = [0u64; 5];
        for n in &self.nodes {
            available[n.source.item as usize] += u64::from(n.remaining);
        }
        for pack in self
            .players
            .iter()
            .map(|p| p.pack)
            .chain(self.buildings.iter().map(|b| b.stock))
        {
            for (t, q) in available.iter_mut().zip(pack) {
                *t += u64::from(q)
            }
        }
        let balanced = (0..5).all(|i| available[i] + self.spent[i] == self.created[i]);
        Ledger {
            created: self.created,
            spent: self.spent,
            available,
            balanced,
        }
    }
    fn node(&self, id: Id) -> Result<usize, Refusal> {
        self.nodes
            .iter()
            .position(|s| s.source.id == id)
            .ok_or(Refusal::UnknownTarget)
    }
    fn storehouse(&self, id: Id) -> Result<usize, Refusal> {
        self.buildings
            .iter()
            .position(|s| s.id == id && s.kind == Structure::Storehouse)
            .ok_or(Refusal::UnknownTarget)
    }
    pub(super) fn target(&self, i: usize, task: Task) -> Result<Cell, Refusal> {
        let p = self.players[i];
        let cell = match task {
            Task::Walk(delta) => return destination(p.at, delta),
            Task::Gather(id) => self.nodes[self.node(id)?].source.at,
            Task::Craft(_) | Task::Eat => p.at,
            Task::Build { at, .. } => at,
            Task::Give { to, .. } => {
                if let Some(j) = seat(to) {
                    self.players[j].at
                } else {
                    self.buildings[self.storehouse(to)?].at
                }
            }
            Task::Take { from, .. } => self.buildings[self.storehouse(from)?].at,
        };
        if !inside(cell) {
            return Err(Refusal::Bounds);
        }
        if !near(p.at, cell) {
            return Err(Refusal::Range);
        }
        Ok(cell)
    }
    fn spend(&mut self, i: usize, cost: Stock) -> Result<(), Refusal> {
        debit(&mut self.players[i].pack, cost)?;
        for (sum, n) in self.spent.iter_mut().zip(cost) {
            *sum += u64::from(n);
        }
        Ok(())
    }
    pub(super) fn perform(&mut self, i: usize, task: Task, at: Cell) -> Result<Effect, Refusal> {
        let p = self.players[i];
        match task {
            Task::Walk(_) => {
                self.players[i].at = at;
                Ok(Effect::Moved)
            }
            Task::Gather(id) => {
                let j = self.node(id)?;
                let node = &mut self.nodes[j];
                let item = node.source.item;
                if node.remaining == 0 {
                    return Err(Refusal::Depleted);
                }
                let count = node.yield_for(p);
                if weight(p.pack) + u16::from(count) > u16::from(PACK) {
                    return Err(Refusal::Full);
                }
                node.remaining -= count;
                self.players[i].pack[item as usize] += count;
                self.players[i].energy = p.energy.saturating_sub(1);
                Ok(Effect::Harvested {
                    source: id,
                    item,
                    count,
                })
            }
            Task::Craft(item) => {
                let cost = match item {
                    Item::Board => self.map.recipes.board,
                    Item::Axe => self.map.recipes.axe,
                    _ => return Err(Refusal::Invalid),
                };
                self.spend(i, cost)?;
                self.players[i].pack[item as usize] += 1;
                self.created[item as usize] += 1;
                Ok(Effect::Crafted(item))
            }
            Task::Build { kind, .. } => {
                if self.buildings.len() >= MAX_BUILDINGS {
                    return Err(Refusal::Limit);
                }
                if self.nodes.iter().any(|n| n.source.at == at)
                    || self.buildings.iter().any(|b| b.at == at)
                {
                    return Err(Refusal::Occupied);
                }
                self.spend(i, self.map.recipes.building(kind))?;
                let id = FIRST_BUILDING + self.buildings.len() as Id;
                self.buildings.push(Building {
                    id,
                    kind,
                    at,
                    stock: [0; 5],
                });
                Ok(Effect::Built(id))
            }
            Task::Give { to, item, count } => self.transfer(p.id, to, item, count),
            Task::Take { from, item, count } => self.transfer(from, p.id, item, count),
            Task::Eat => {
                if p.energy == 100 {
                    return Err(Refusal::Rested);
                }
                self.spend(i, [0, 0, 1, 0, 0])?;
                self.players[i].energy = (p.energy + 25).min(100);
                Ok(Effect::Ate)
            }
        }
    }
    fn stock(&mut self, id: Id) -> Result<&mut Stock, Refusal> {
        if let Some(i) = seat(id) {
            Ok(&mut self.players[i].pack)
        } else {
            let j = self.storehouse(id)?;
            Ok(&mut self.buildings[j].stock)
        }
    }
    fn transfer(&mut self, from: Id, to: Id, item: Item, count: u8) -> Result<Effect, Refusal> {
        if from == to || count == 0 {
            return Err(Refusal::Invalid);
        }
        let index = item as usize;
        if self.stock(from)?[index] < count {
            return Err(Refusal::Missing);
        }
        let cap = if seat(to).is_some() { PACK } else { STORAGE };
        if weight(*self.stock(to)?) + u16::from(count) > u16::from(cap) {
            return Err(Refusal::Full);
        }
        self.stock(from)?[index] -= count;
        self.stock(to)?[index] += count;
        Ok(Effect::Transferred {
            from,
            to,
            item,
            count,
        })
    }
}
