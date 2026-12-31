use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Phase {
    Explore = 0,
    Encounter = 1,
    Return = 2,
    Won = 3,
    Frozen = 4,
    Settlement = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Kind {
    Player = 0,
    Boss = 1,
    Site = 2,
    Animal = 3,
    Node = 4,
    Building = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Actor {
    pub kind: Kind,
    pub id: u64,
    pub at: [i32; 2],
    pub value: u32,
    pub tag: u8,
}

impl Actor {
    pub(super) fn key(&self) -> (Kind, u64) {
        (self.kind, self.id)
    }

    pub fn player(index: usize, at: [i32; 2], value: u32, tag: u8) -> Self {
        Self {
            kind: Kind::Player,
            id: index as u64 + 1,
            at,
            value,
            tag,
        }
    }

    fn distance(self, center: [i32; 2]) -> u64 {
        let [dx, dz] = [0, 1].map(|i| u64::from(self.at[i].abs_diff(center[i])));
        (dx * dx).saturating_add(dz * dz)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct View {
    pub at: u64,
    pub phase: Phase,
    pub actors: Vec<Actor>,
}

/// The limits of one game. A host applies them to its own view, a reader to a received one.
pub struct Scope {
    /// Identifies the game on the wire. No two games may share it.
    pub wire: u8,
    pub phases: &'static [Phase],
    pub radius: u64,
    pub bounds: Range<i32>,
    /// Whether an actor may appear in a phase in the view of a seat.
    pub allows: fn(Phase, &Actor, u64) -> bool,
}

/// The state of one game as its observers see it.
pub trait Scene {
    fn scope(&self) -> &'static Scope;
    /// Offers the actors near a seat, counted from zero. Returns the clock and the phase.
    fn show(&self, slot: usize, view: &mut Selection) -> io::Result<(u64, Phase)>;
}

impl Subscription {
    pub fn project(self, scene: &dyn Scene) -> io::Result<View> {
        if scene.scope().wire != self.scope.wire {
            return Err(invalid("Wrong observation game"));
        }
        let mut selection = Selection {
            center: [0, 0],
            radius: self.scope.radius,
            seat: u64::from(self.seat),
            limit: self.capacity(),
            ranked: Vec::with_capacity(self.capacity()),
        };
        let (at, phase) = scene.show(usize::from(self.seat - 1), &mut selection)?;
        let mut actors: Vec<_> = selection
            .ranked
            .into_iter()
            .map(|(_, actor)| actor)
            .collect();
        actors.sort_unstable_by_key(Actor::key);
        let view = View { at, phase, actors };
        view.validate(self)?;
        Ok(view)
    }
}

type Rank = (u8, u64, Kind, u64);

/// The nearest actors that fit into the byte budget of one reader.
pub struct Selection {
    center: [i32; 2],
    radius: u64,
    seat: u64,
    limit: usize,
    ranked: Vec<(Rank, Actor)>,
}

impl Selection {
    /// Sets the point from which distances count. Call this before [`Self::consider`].
    pub fn center(&mut self, at: [i32; 2]) {
        self.center = at;
    }

    // Keep only the best K while visiting the map. Iteration order and the
    // number of off-screen actors cannot change the cap or break a tie.
    pub fn consider(&mut self, actor: Actor) {
        let d = actor.distance(self.center);
        if d > self.radius.pow(2) {
            return;
        }
        let priority = match actor.kind {
            Kind::Player if actor.id == self.seat => 0,
            Kind::Boss => 1,
            Kind::Player => 2,
            _ => 3,
        };
        let rank = (priority, d, actor.kind, actor.id);
        let i = self.ranked.partition_point(|(r, _)| *r < rank);
        if i < self.limit {
            if self.ranked.len() == self.limit {
                self.ranked.pop();
            }
            self.ranked.insert(i, (rank, actor));
        }
    }
}

impl View {
    pub(super) fn validate(&self, sub: Subscription) -> io::Result<()> {
        let owner = u64::from(sub.seat);
        let scope = sub.scope;
        if !scope.phases.contains(&self.phase) {
            return Err(invalid("Invalid phase for observation scope"));
        }
        let center = self
            .actors
            .iter()
            .find(|r| r.key() == (Kind::Player, owner))
            .ok_or_else(|| invalid("Missing observation owner"))?
            .at;
        for actor in &self.actors {
            if !(scope.allows)(self.phase, actor, owner)
                || !actor.at.iter().all(|v| scope.bounds.contains(v))
                || actor.distance(center) > scope.radius.pow(2)
            {
                return Err(invalid("Invalid actor for observation scope"));
            }
        }
        Ok(())
    }
}
