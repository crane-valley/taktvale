use super::{FORMAT_VERSION, Nav, Node, Point, Stamp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_EXPANSIONS_PER_TICK: u32 = 256;
pub const MAX_SEARCH_NODES: u32 = 16_384;

/// Stable lexicographic dispatch order is entity, generation, then sequence.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestId {
    pub entity: u64,
    pub generation: u32,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub per_tick: u32,
    pub expansions: u32,
    pub discovered: u32,
    pub frontier: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            per_tick: 32,
            expansions: 4096,
            discovered: 4096,
            frontier: 1024,
        }
    }
}

impl Budget {
    fn valid(self) -> bool {
        (1..=MAX_EXPANSIONS_PER_TICK).contains(&self.per_tick)
            && (self.per_tick..=MAX_SEARCH_NODES).contains(&self.expansions)
            && (1..=MAX_SEARCH_NODES).contains(&self.discovered)
            && (1..=self.discovered).contains(&self.frontier)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: RequestId,
    pub stamp: Stamp,
    pub start: Point,
    pub goal: Point,
    pub eligible_tick: u64,
    pub budget: Budget,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Endpoint {
    Start,
    Goal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum EndpointIssue {
    OutsideWorld,
    WrongPlane,
    Unloaded,
    Unsupported,
    Obstructed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum StartError {
    InvalidId,
    InvalidBudget,
    TickOverflow,
    Stale {
        wanted: Stamp,
        actual: Stamp,
    },
    InvalidEndpoint {
        endpoint: Endpoint,
        issue: EndpointIssue,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum TickError {
    OutOfOrder { expected: u64, received: u64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Failure {
    ExpansionLimit,
    DiscoveredLimit,
    FrontierLimit,
    CostOverflow,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Path {
    pub request: RequestId,
    pub stamp: Stamp,
    /// Cardinal cell-to-cell steps. The two endpoint connectors are outside this cost.
    pub steps: u32,
    pub waypoints: Vec<Point>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum SearchStatus {
    Pending,
    Found(Path),
    Unreachable,
    Invalidated { wanted: Stamp, actual: Stamp },
    Limited(Failure),
}

/// Replay the full slices from the original request on the exact committed graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub format: u16,
    pub request: Request,
    pub slices: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum RestoreError {
    UnsupportedFormat,
    Start(StartError),
    InvalidSlices,
    AlreadyEnded,
}

type Priority = (u64, u32, Node);

#[derive(Clone)]
struct Record {
    cost: u32,
    predecessor: Option<Node>,
}

pub struct Search {
    request: Request,
    goal: Node,
    frontier: BTreeSet<Priority>,
    records: BTreeMap<Node, Record>,
    status: SearchStatus,
    expanded: u32,
    slices: u32,
}

impl Nav {
    pub fn begin(&self, request: Request) -> Result<Search, StartError> {
        if request.id.entity == 0 {
            return Err(StartError::InvalidId);
        }
        if !request.budget.valid() {
            return Err(StartError::InvalidBudget);
        }
        if !self.is_current(request.stamp) {
            return Err(StartError::Stale {
                wanted: request.stamp,
                actual: self.stamp(),
            });
        }
        let ticks = request.budget.expansions.div_ceil(request.budget.per_tick);
        if request
            .eligible_tick
            .checked_add(u64::from(ticks - 1))
            .is_none()
        {
            return Err(StartError::TickOverflow);
        }
        let start =
            self.snap(request.start, true)
                .map_err(|issue| StartError::InvalidEndpoint {
                    endpoint: Endpoint::Start,
                    issue,
                })?;
        let goal = self
            .snap(request.goal, false)
            .map_err(|issue| StartError::InvalidEndpoint {
                endpoint: Endpoint::Goal,
                issue,
            })?;
        let key = priority(start, 0, goal).expect("bounded world distance");
        Ok(Search {
            request,
            goal,
            frontier: BTreeSet::from([key]),
            records: BTreeMap::from([(
                start,
                Record {
                    cost: 0,
                    predecessor: None,
                },
            )]),
            status: SearchStatus::Pending,
            expanded: 0,
            slices: 0,
        })
    }

    /// The outer save must identify the same cooked inputs and committed solids.
    pub fn restore(&self, checkpoint: Checkpoint) -> Result<Search, RestoreError> {
        if checkpoint.format != FORMAT_VERSION {
            return Err(RestoreError::UnsupportedFormat);
        }
        let mut search = self
            .begin(checkpoint.request)
            .map_err(RestoreError::Start)?;
        if checkpoint
            .slices
            .checked_mul(checkpoint.request.budget.per_tick)
            .is_none_or(|n| n >= checkpoint.request.budget.expansions)
        {
            return Err(RestoreError::InvalidSlices);
        }
        for _ in 0..checkpoint.slices {
            let tick = search.next_tick().ok_or(RestoreError::AlreadyEnded)?;
            search.advance(self, tick).expect("replayed tick order");
        }
        if search.status != SearchStatus::Pending {
            return Err(RestoreError::AlreadyEnded);
        }
        Ok(search)
    }
}

impl Search {
    // Keep speculative work small. A larger frontier stays on the authority.
    pub(super) fn fork_pending(&self) -> Option<Self> {
        const MAX_RECORDS: usize = 512;
        if self.records.len() > MAX_RECORDS || self.status != SearchStatus::Pending {
            return None;
        }
        Some(Self {
            request: self.request,
            goal: self.goal,
            frontier: self.frontier.clone(),
            records: self.records.clone(),
            status: SearchStatus::Pending,
            expanded: self.expanded,
            slices: self.slices,
        })
    }

    pub fn status(&self) -> &SearchStatus {
        &self.status
    }

    pub fn expanded(&self) -> u32 {
        self.expanded
    }

    pub fn next_tick(&self) -> Option<u64> {
        (self.status == SearchStatus::Pending)
            .then(|| self.request.eligible_tick + u64::from(self.slices))
    }

    pub fn checkpoint(&self) -> Option<Checkpoint> {
        (self.status == SearchStatus::Pending).then_some(Checkpoint {
            format: FORMAT_VERSION,
            request: self.request,
            slices: self.slices,
        })
    }

    pub fn advance(&mut self, nav: &Nav, tick: u64) -> Result<&SearchStatus, TickError> {
        if !nav.is_current(self.request.stamp)
            && !matches!(self.status, SearchStatus::Invalidated { .. })
        {
            self.finish(SearchStatus::Invalidated {
                wanted: self.request.stamp,
                actual: nav.stamp(),
            });
        }
        let Some(expected) = self.next_tick() else {
            return Ok(&self.status);
        };
        if tick != expected {
            return Err(TickError::OutOfOrder {
                expected,
                received: tick,
            });
        }
        let budget = self.request.budget;
        self.slices += 1;
        for _ in 0..budget.per_tick {
            let Some((_, cost, node)) = self.frontier.pop_first() else {
                self.finish(SearchStatus::Unreachable);
                break;
            };
            self.expanded += 1;
            if node == self.goal {
                let result = self.build_path(nav.plane, cost);
                self.finish(SearchStatus::Found(result));
                break;
            }
            if let Err(reason) = self.discover(nav, node, cost) {
                self.finish(SearchStatus::Limited(reason));
                break;
            }
            if self.frontier.is_empty() {
                self.finish(SearchStatus::Unreachable);
                break;
            }
            if self.expanded == budget.expansions {
                self.finish(SearchStatus::Limited(Failure::ExpansionLimit));
                break;
            }
        }
        Ok(&self.status)
    }

    fn discover(&mut self, nav: &Nav, node: Node, cost: u32) -> Result<(), Failure> {
        let cost = cost.checked_add(1).ok_or(Failure::CostOverflow)?;
        let budget = self.request.budget;
        for next in nav.neighbors(node) {
            if let Some(old) = self.records.get(&next) {
                if old.cost <= cost {
                    continue;
                }
                let previous = priority(next, old.cost, self.goal).ok_or(Failure::CostOverflow)?;
                self.frontier.remove(&previous);
            } else if self.records.len() >= budget.discovered as usize {
                return Err(Failure::DiscoveredLimit);
            }
            if self.frontier.len() >= budget.frontier as usize {
                return Err(Failure::FrontierLimit);
            }
            let key = priority(next, cost, self.goal).ok_or(Failure::CostOverflow)?;
            self.records.insert(
                next,
                Record {
                    cost,
                    predecessor: Some(node),
                },
            );
            self.frontier.insert(key);
        }
        Ok(())
    }

    fn build_path(&self, plane: i64, cost: u32) -> Path {
        let start = self.request.start;
        let goal = self.request.goal;
        let mut waypoints = Vec::with_capacity(cost as usize + 5);
        if start == goal {
            waypoints.push(start);
        } else {
            let mut node = self.goal;
            loop {
                waypoints.push(node.point(plane));
                let Some(previous) = self.records[&node].predecessor else {
                    break;
                };
                node = previous;
            }
            let start_centre = node.point(plane);
            waypoints.push([start_centre[0], plane, start[2]]);
            waypoints.push(start);
            waypoints.reverse();
            let goal_centre = self.goal.point(plane);
            waypoints.push([goal[0], plane, goal_centre[2]]);
            waypoints.push(goal);
            waypoints.dedup();
        }
        Path {
            request: self.request.id,
            stamp: self.request.stamp,
            steps: cost,
            waypoints,
        }
    }

    fn finish(&mut self, status: SearchStatus) {
        self.frontier.clear();
        self.records.clear();
        self.status = status;
    }
}

fn priority(node: Node, cost: u32, goal: Node) -> Option<Priority> {
    let [x, z] = node.grid();
    let [gx, gz] = goal.grid();
    let distance = x.abs_diff(gx).checked_add(z.abs_diff(gz))?;
    Some((distance.checked_add(u64::from(cost))?, cost, node))
}
