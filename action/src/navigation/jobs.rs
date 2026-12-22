//! Prepare one fixed A* slice per eligible request, then commit in request order.
use super::{Checkpoint, MAX_SEARCH_NODES, Nav, Request, RequestId, Search, SearchStatus};
pub use crate::jobs::Delivery;
use crate::jobs::{Ticket, Workers};
use serde::Serialize;
use std::{collections::BTreeMap, io, sync::Arc};

#[cfg(test)]
mod tests;

pub const MAX_REQUESTS: usize = 32;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Counts {
    pub graph_copies: u32,
    pub issued: u32,
    pub applied: u32,
    pub superseded: u32,
    pub expired: u32,
    pub inline: u32,
    pub slices: u32,
    pub expansions: u32,
    pub reversed_batches: u32,
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn advance(search: &mut Search, nav: &Nav, tick: u64) -> io::Result<()> {
    search
        .advance(nav, tick)
        .map_err(|_| invalid("Unexpected path slice tick"))?;
    Ok(())
}

struct Proposal {
    before: Checkpoint,
    search: Search,
}

pub(crate) struct Planner {
    delivery: Delivery,
    graph: Option<Arc<Nav>>,
    held: Option<Ticket<Proposal>>,
    counts: Counts,
}

impl Planner {
    pub fn new(delivery: Delivery) -> Self {
        Self {
            delivery,
            graph: None,
            held: None,
            counts: Counts::default(),
        }
    }

    pub fn on<'a>(&'a mut self, workers: &'a mut Workers) -> Schedule<'a> {
        Schedule {
            planner: self,
            workers,
        }
    }

    fn discard_late(&mut self) -> io::Result<()> {
        if let Some(result) = self.held.take() {
            result.collect()?;
            self.counts.expired += 1;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<Counts> {
        self.discard_late()?;
        Ok(self.counts)
    }

    fn snapshot(&mut self, nav: &Nav) -> Arc<Nav> {
        if let Some(graph) = &self.graph
            && nav.is_current(graph.stamp())
        {
            return graph.clone();
        }
        self.counts.graph_copies += 1;
        let graph = Arc::new(nav.clone());
        self.graph = Some(graph.clone());
        graph
    }
}

pub(crate) struct Schedule<'a> {
    planner: &'a mut Planner,
    workers: &'a mut Workers,
}

pub(crate) struct Batch<'a> {
    planner: &'a mut Planner,
    tick: u64,
    tickets: Vec<Ticket<Proposal>>,
}

impl<'a> Schedule<'a> {
    pub fn prepare(self, nav: &Nav, tick: u64, searches: &[Search]) -> io::Result<Batch<'a>> {
        let planner = self.planner;
        planner.discard_late()?;
        let mut tickets = Vec::new();
        if self.workers.count() != 0 {
            for query in searches {
                let Some(before) = query.checkpoint() else {
                    continue;
                };
                if query.next_tick() != Some(tick) || !nav.is_current(before.request.stamp) {
                    return Err(invalid("Path job outside its live request"));
                }
                let Some(mut search) = query.fork_pending() else {
                    continue;
                };
                let graph = planner.snapshot(nav);
                let result = self.workers.send(move || {
                    advance(&mut search, &graph, tick)?;
                    Ok(Proposal { before, search })
                })?;
                planner.counts.issued += 1;
                if planner.delivery == Delivery::Late && planner.held.is_none() {
                    planner.held = Some(result);
                } else {
                    tickets.push(result);
                }
            }
        }
        if planner.delivery == Delivery::Reverse && tickets.len() > 1 {
            tickets.reverse();
            planner.counts.reversed_batches += 1;
        }
        Ok(Batch {
            planner,
            tick,
            tickets,
        })
    }
}

impl Batch<'_> {
    pub fn apply(self, nav: &Nav, searches: &mut [Search]) -> io::Result<()> {
        let mut results = BTreeMap::new();
        for ticket in self.tickets {
            let proposal = ticket.collect()?;
            if results
                .insert(proposal.before.request.id, proposal)
                .is_some()
            {
                return Err(invalid("Duplicate path job"));
            }
        }
        let counts = &mut self.planner.counts;
        for current in searches {
            let Some(before) = current.checkpoint() else {
                advance(current, nav, self.tick)?;
                continue;
            };
            if current.next_tick() != Some(self.tick) || !nav.is_current(before.request.stamp) {
                return Err(invalid("Invalid path at the application boundary"));
            }
            let previous = current.expanded();
            // Commands can replace the route after dispatch. Matching the entity
            // alone would let a pre-edit path cross a newly placed obstacle.
            match results.remove(&before.request.id) {
                Some(job) if job.before == before => {
                    *current = job.search;
                    counts.applied += 1;
                }
                stale => {
                    counts.superseded += u32::from(stale.is_some());
                    advance(current, nav, self.tick)?;
                    counts.inline += 1;
                }
            }
            counts.slices += 1;
            counts.expansions += current.expanded() - previous;
        }
        counts.superseded += results.len() as u32;
        Ok(())
    }
}

pub struct Finished {
    pub id: RequestId,
    pub slices: u32,
    pub expanded: u32,
    pub status: SearchStatus,
}

/// Run a bounded group with one eligible tick and stable, unique request IDs.
pub fn group(
    nav: &Nav,
    requests: &[Request],
    workers: u8,
    delivery: Delivery,
) -> io::Result<(Vec<Finished>, Counts)> {
    if !(1..=MAX_REQUESTS).contains(&requests.len()) {
        return Err(invalid("Expected one to 32 path requests"));
    }
    let tick = requests[0].eligible_tick;
    let mut sorted = requests.to_vec();
    sorted.sort_unstable_by_key(|r| r.id);
    if sorted.windows(2).any(|p| p[0].id == p[1].id)
        || sorted.iter().any(|r| r.eligible_tick != tick)
    {
        return Err(invalid("Expected distinct path IDs and one eligible tick"));
    }
    if sorted
        .iter()
        .map(|r| u64::from(r.budget.expansions))
        .sum::<u64>()
        > u64::from(MAX_SEARCH_NODES)
    {
        return Err(invalid("Combined expansion budget exceeds group limit"));
    }
    let mut searches = sorted
        .iter()
        .map(|&request| {
            nav.begin(request)
                .map_err(|_| invalid("Invalid path group request"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut pool = Workers::open(workers)?;
    let mut planner = Planner::new(delivery);
    let mut ticks = vec![0; searches.len()];
    while let Some(tick) = searches.iter().find_map(Search::next_tick) {
        for (count, query) in ticks.iter_mut().zip(&searches) {
            *count += u32::from(query.next_tick().is_some());
        }
        let batch = planner.on(&mut pool).prepare(nav, tick, &searches)?;
        batch.apply(nav, &mut searches)?;
    }
    let results = sorted
        .iter()
        .zip(searches)
        .zip(ticks)
        .map(|((request, query), slices)| Finished {
            id: request.id,
            slices,
            expanded: query.expanded(),
            status: query.status().clone(),
        })
        .collect();
    Ok((results, planner.finish()?))
}
