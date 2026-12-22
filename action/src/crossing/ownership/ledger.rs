//! A carrier and its bundle share one resident row and one generation.
use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub log: u32,
    pub first: u16,
    pub count: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Resident {
    pub entity: u8,
    pub generation: u32,
    pub cell: Cell,
    pub origin: Position,
    pub feet: Position,
    pub bundle: Option<Bundle>,
}

impl Resident {
    fn place(grid: Grid, entity: u8, point: Point) -> io::Result<Self> {
        let feet = grid.place(point)?;
        let cell = grid.cell(feet);
        Ok(Self {
            entity,
            generation: 1,
            cell,
            origin: grid.origin(cell)?,
            feet,
            bundle: None,
        })
    }
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize)]
pub struct Stock {
    pub harvested: u16,
    pub at_log: u16,
    pub delivered: u16,
    pub available: u16,
    pub building: u16,
    pub fuel: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(super) struct Ledger {
    residents: [Resident; 5],
    timber: Stock,
    transfers: u32,
    loaded_transfers: u32,
}

fn points(state: &State) -> [Point; 5] {
    let [a, b, c, d] = state.players;
    [a, b, c, d, state.creature]
}

impl Ledger {
    pub(super) fn new(grid: Grid, state: &State) -> io::Result<Self> {
        let [a, b, c, d, e] = points(state);
        Ok(Self {
            residents: [
                Resident::place(grid, 1, a)?,
                Resident::place(grid, 2, b)?,
                Resident::place(grid, 3, c)?,
                Resident::place(grid, 4, d)?,
                Resident::place(grid, 5, e)?,
            ],
            timber: Stock::default(),
            transfers: 0,
            loaded_transfers: 0,
        })
    }

    pub(super) fn members(&self) -> &[Resident; 5] {
        &self.residents
    }
    pub(super) fn stock(&self) -> Stock {
        self.timber
    }

    fn account(&mut self, intent: &Intent, plan: &plan::Plan) -> io::Result<()> {
        let row = &mut self.residents[usize::from(intent.seat - 1)];
        let stock = &mut self.timber;
        let error = || invalid("Inconsistent crossing timber transaction");
        match intent.outcome {
            Outcome::Committed {
                replaced: Some(_), ..
            } => {
                if stock.harvested != 0 {
                    return Err(error());
                }
                stock.harvested = plan.timber;
                if plan.hauling.is_some() {
                    stock.at_log = plan.timber;
                } else {
                    stock.delivered = plan.timber;
                    stock.available = plan.timber;
                }
            }
            Outcome::PickedUp { count, at_log } => {
                if row.bundle.is_some()
                    || count == 0
                    || stock.at_log.checked_sub(count) != Some(at_log)
                {
                    return Err(error());
                }
                row.bundle = Some(Bundle {
                    log: plan.log.id,
                    first: stock.harvested - stock.at_log,
                    count,
                });
                stock.at_log = at_log;
            }
            Outcome::Deposited { count, timber } => {
                if row.bundle.take().is_none_or(|b| b.count != count) {
                    return Err(error());
                }
                stock.delivered = stock.delivered.checked_add(count).ok_or_else(error)?;
                stock.available = stock.available.checked_add(count).ok_or_else(error)?;
                if stock.available != timber {
                    return Err(error());
                }
            }
            Outcome::Committed { replaced: None, .. } => {
                if stock.building != 0 {
                    return Err(error());
                }
                stock.available = stock.available.checked_sub(plan.cost).ok_or_else(error)?;
                stock.building = plan.cost;
            }
            Outcome::Tended { .. } => {
                stock.available = stock.available.checked_sub(1).ok_or_else(error)?;
                stock.fuel = stock.fuel.checked_add(1).ok_or_else(error)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn verify(&self, state: &State) -> io::Result<()> {
        let stock = self.timber;
        let freight = state.hauling.unwrap_or_default();
        let loads: [u16; 4] =
            std::array::from_fn(|i| self.residents[i].bundle.map_or(0, |b| b.count));
        let in_transit: u32 = loads.into_iter().map(u32::from).sum();
        if loads != freight.carried
            || stock.at_log != freight.at_log
            || stock.available != state.supplies.timber
            || (stock.harvested != 0) != state.supplies.felled_by.is_some()
            || (stock.building != 0) != state.supplies.built_by.is_some()
            || u32::from(stock.at_log) + in_transit + u32::from(stock.delivered)
                != u32::from(stock.harvested)
            || u32::from(stock.available) + u32::from(stock.building) + u32::from(stock.fuel)
                != u32::from(stock.delivered)
        {
            return Err(invalid("Timber failed conservation at owner boundary"));
        }
        Ok(())
    }

    pub(super) fn propose(&self, grid: Grid, frame: &Frame, mission: &Mission) -> io::Result<Self> {
        let mut next = *self;
        for event in &frame.commands {
            next.account(event, &mission.plan)?;
        }
        for (row, point) in next.residents.iter_mut().zip(points(&frame.after)) {
            row.feet = grid.place(point)?;
            let destination = grid.cell(row.feet);
            if destination != row.cell {
                row.generation = row
                    .generation
                    .checked_add(1)
                    .ok_or_else(|| invalid("Owner generation exhausted"))?;
                row.cell = destination;
                row.origin = grid.origin(destination)?;
                next.transfers += 1;
                next.loaded_transfers += u32::from(row.bundle.is_some());
            }
        }
        next.verify(&frame.after)?;
        Ok(next)
    }

    pub(super) fn moves(&self, next: &Self) -> Vec<Value> {
        self.residents
            .iter()
            .zip(next.residents)
            .filter(|(a, b)| a.cell != b.cell)
            .map(|(a, b)| json!({"entity":a.entity,"from":a,"to":b}))
            .collect()
    }
}
