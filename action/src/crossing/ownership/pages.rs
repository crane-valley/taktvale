//! Assemble collision pages off the authority thread. Only the authority admits a result.
use super::*;
use ledger::Resident;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Direct,
    Reverse,
    Late,
}

#[derive(Default, Serialize)]
struct Counters {
    prepared: u32,
    reused: u32,
    reversed_batches: u32,
    fallbacks: u32,
    discarded: u32,
    peak_resident: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Key {
    cell: Cell,
    terrain: Stamp,
    boundary: u32,
}

#[derive(Clone)]
struct Job {
    key: Key,
    grid: Grid,
    solids: Vec<Solid>,
}

struct Page {
    key: Key,
    space: Space,
}

impl Job {
    fn build(self) -> io::Result<Page> {
        let mut list = Vec::new();
        let origin = self.grid.origin(self.key.cell)?.world();
        for solid in self.solids {
            let min = self.grid.place(solid.min)?.world();
            let max = self.grid.place(solid.max)?.world();
            // Keep any box touching a resident's footprint across the page boundary.
            if [0, 2].into_iter().all(|i| {
                min[i] <= origin[i] + self.grid.edge + space3::RADIUS
                    && max[i] >= origin[i] - space3::RADIUS
            }) {
                list.push(Solid {
                    id: solid.id,
                    min,
                    max,
                });
            }
        }
        let space = Space::new(list).map_err(|_| invalid("Invalid ownership collision page"))?;
        Ok(Page {
            key: self.key,
            space,
        })
    }
}

enum Ticket {
    Ready(io::Result<Page>),
    Sent(Receiver<io::Result<Page>>),
}
impl Ticket {
    fn collect(self) -> io::Result<Page> {
        match self {
            Self::Ready(v) => v,
            Self::Sent(rx) => rx
                .recv()
                .map_err(|_| invalid("Owner page worker stopped"))?,
        }
    }
}

struct Task(Job, mpsc::Sender<io::Result<Page>>);

#[derive(Default)]
struct Workers {
    queue: Vec<SyncSender<Task>>,
    handles: Vec<JoinHandle<()>>,
    sent: usize,
}

impl Workers {
    fn open(count: u8) -> io::Result<Self> {
        if count > 4 {
            return Err(invalid("Use zero to four page workers"));
        }
        let mut pool = Self::default();
        for _ in 0..count {
            let (tx, rx) = mpsc::sync_channel::<Task>(5);
            pool.handles
                .push(
                    thread::Builder::new()
                        .name("crossing-page".into())
                        .spawn(move || {
                            while let Ok(Task(job, output)) = rx.recv() {
                                let _ = output.send(job.build());
                            }
                        })?,
                );
            pool.queue.push(tx);
        }
        Ok(pool)
    }

    fn send(&mut self, job: Job) -> io::Result<Ticket> {
        if self.queue.is_empty() {
            return Ok(Ticket::Ready(job.build()));
        }
        let (tx, rx) = mpsc::channel();
        self.queue[self.sent % self.queue.len()]
            .send(Task(job, tx))
            .map_err(|_| invalid("Page queue disconnected"))?;
        self.sent += 1;
        Ok(Ticket::Sent(rx))
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.queue.clear();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

pub(super) struct Cache {
    grid: Grid,
    pages: BTreeMap<Cell, Page>,
    pool: Workers,
    delivery: Delivery,
    held: Option<Ticket>,
    counts: Counters,
}

impl Cache {
    pub(super) fn new(grid: Grid, workers: u8, delivery: Delivery) -> io::Result<Self> {
        Ok(Self {
            grid,
            pages: BTreeMap::new(),
            pool: Workers::open(workers)?,
            delivery,
            held: None,
            counts: Counters::default(),
        })
    }

    fn discard(&mut self, now: Option<u32>) -> io::Result<()> {
        if let Some(ticket) = self.held.take() {
            let page = ticket.collect()?;
            if now.is_some_and(|t| page.key.boundary >= t) {
                return Err(invalid("Expected an expired owner job"));
            }
            self.counts.discarded += 1;
        }
        Ok(())
    }

    pub(super) fn admit(
        &mut self,
        view: &CrossingView,
        residents: &[Resident; 5],
    ) -> io::Result<()> {
        let boundary = view.state.tick;
        self.discard(Some(boundary))?;
        let terrain = view.state.terrain;
        let required: BTreeSet<Cell> = residents.iter().map(|r| r.cell).collect();
        let mut tickets = Vec::new();
        for &cell in &required {
            if self
                .pages
                .get(&cell)
                .is_some_and(|page| page.key.terrain == terrain)
            {
                self.counts.reused += 1;
                continue;
            }
            let key = Key {
                cell,
                terrain,
                boundary,
            };
            let job = Job {
                key,
                grid: self.grid,
                solids: view.solids.clone(),
            };
            self.counts.prepared += 1;
            let ticket = if self.delivery == Delivery::Late && self.held.is_none() {
                self.held = Some(self.pool.send(job.clone())?);
                self.counts.fallbacks += 1;
                Ticket::Ready(job.build())
            } else {
                self.pool.send(job)?
            };
            tickets.push((key, ticket));
        }
        if self.delivery == Delivery::Reverse && tickets.len() > 1 {
            tickets.reverse();
            self.counts.reversed_batches += 1;
        }
        let mut arrivals = BTreeMap::new();
        for (expected, ticket) in tickets {
            let page = ticket.collect()?;
            if page.key != expected || arrivals.insert(expected.cell, page).is_some() {
                return Err(invalid("Stale or duplicate ownership page"));
            }
        }
        for row in residents {
            let page = arrivals
                .get(&row.cell)
                .or_else(|| self.pages.get(&row.cell))
                .ok_or_else(|| invalid("Missing ownership page"))?;
            if page.key.terrain != terrain
                || self.grid.cell(row.feet) != row.cell
                || !page
                    .space
                    .spawn(row.feet.world())
                    .is_ok_and(|body| body.support() == Some(1))
            {
                return Err(invalid(
                    "Destination does not support the crossing resident",
                ));
            }
        }
        self.pages.retain(|cell, _| required.contains(cell));
        self.pages.append(&mut arrivals);
        self.counts.peak_resident = self.counts.peak_resident.max(self.pages.len() as u32);
        Ok(())
    }

    pub(super) fn finish(mut self, mut response: Value) -> io::Result<Value> {
        self.discard(None)?;
        response["pages"] =
            json!({"workers":self.pool.queue.len(),"delivery":self.delivery,"counts":self.counts});
        Ok(response)
    }
}
