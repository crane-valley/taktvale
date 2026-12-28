use super::*;
use crate::{
    camp::{Camp, Mode},
    frontier::{self, Stage},
    wilds,
};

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
    /// Horizontal coordinates in eighths of a metre or settlement cells.
    pub at: [i32; 2],
    pub value: u32,
    pub tag: u8,
}

impl Actor {
    pub(super) fn key(&self) -> (Kind, u64) {
        (self.kind, self.id)
    }

    fn player(index: usize, at: [i32; 2], value: u32, tag: u8) -> Self {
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
    /// Source boundary of the last visible change, not a command receipt.
    pub at: u64,
    pub phase: Phase,
    pub actors: Vec<Actor>,
}

const SUBDIVISIONS: i32 = 8;
const FIELD_RADIUS: u64 = (24 * SUBDIVISIONS) as u64;
const CAMP_RADIUS: u64 = 24;

impl Subscription {
    pub fn project(self, source: Source<'_>) -> io::Result<View> {
        let slot = usize::from(self.seat - 1);
        let mut selection = Selection {
            center: [0, 0],
            radius: 0,
            seat: u64::from(self.seat),
            limit: self.capacity(),
            ranked: Vec::with_capacity(self.capacity()),
        };
        let (at, phase) = match (self.game, source) {
            (Game::Emberford, Source::Emberford(game)) => (
                u64::from(game.state().tick),
                selection.expedition(game, slot)?,
            ),
            (Game::Alder, Source::Alder(camp, cursor)) => {
                selection.settlement(camp, slot);
                (cursor, Phase::Settlement)
            }
            _ => return Err(invalid("Wrong observation game")),
        };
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

struct Selection {
    center: [i32; 2],
    radius: u64,
    seat: u64,
    limit: usize,
    ranked: Vec<(Rank, Actor)>,
}

impl Selection {
    // Keep only the best K while visiting the map. Iteration order and the
    // number of off-screen actors cannot change the cap or break a tie.
    fn consider(&mut self, actor: Actor) {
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

    fn expedition(&mut self, game: &frontier::Game, slot: usize) -> io::Result<Phase> {
        let state = game.state();
        self.radius = FIELD_RADIUS;
        let phase = match state.stage {
            Stage::Explore => Phase::Explore,
            Stage::Return => Phase::Return,
            Stage::Won => Phase::Won,
            Stage::Frozen => Phase::Frozen,
            Stage::Encounter => {
                let arena = game.hunt().state();
                self.center = arena_at(arena.members[slot].body.feet().world())?;
                for (i, p) in arena.members.iter().enumerate() {
                    self.consider(Actor::player(
                        i,
                        arena_at(p.body.feet().world())?,
                        p.hp.into(),
                        p.swing.is_some().into(),
                    ));
                }
                self.consider(Actor {
                    kind: Kind::Boss,
                    id: 1,
                    at: arena_at(arena.boss.at)?,
                    value: arena.boss.hp,
                    tag: arena.boss.cast.is_some().into(),
                });
                return Ok(Phase::Encounter);
            }
        };
        self.center = field_at(state.team[slot].at);
        for (i, p) in state.team.iter().enumerate() {
            self.consider(Actor::player(
                i,
                field_at(p.at),
                if i == slot { p.warmth.into() } else { 0 },
                0,
            ));
        }
        let world = game.wildlife();
        for (i, site) in game.mission().land.sites.iter().enumerate() {
            use frontier::Kind::*;
            self.consider(Actor {
                kind: Kind::Site,
                id: i as u64,
                at: site.at.map(|x| x * SUBDIVISIONS),
                value: u32::from(state.renew[i] <= world.tick()),
                tag: match site.kind {
                    Timber => 0,
                    Stone => 1,
                    Berries => 2,
                    Forge => 3,
                    Hearth => 4,
                    Den => 5,
                    Beacon => 6,
                    Post => 7,
                },
            });
        }
        for cell in world.interest(slot as u8).map_err(invalid)? {
            for animal in world.animals(cell).unwrap_or_default() {
                let at = [0, 1].map(|i| cell[i] * wilds::SIDE + animal.local[i]);
                self.consider(Actor {
                    kind: Kind::Animal,
                    id: animal.id,
                    at: field_at(at),
                    value: match animal.motion {
                        wilds::Motion::Rest => 0,
                        wilds::Motion::Walk => 1,
                        wilds::Motion::Flee => 2,
                    },
                    tag: match animal.kind {
                        wilds::Kind::Hart => 1,
                        wilds::Kind::Hare => 2,
                        wilds::Kind::Boar => 3,
                        wilds::Kind::Traveller => return Err(invalid("Invalid herd member")),
                    },
                });
            }
        }
        Ok(phase)
    }

    fn settlement(&mut self, world: &Camp, slot: usize) {
        self.center = world.players()[slot].at.map(i32::from);
        self.radius = CAMP_RADIUS;
        let visible = |at| {
            !matches!(
                world.regions()[camp::chunk(at) as usize].mode,
                Mode::Unloaded | Mode::Sleep
            )
        };
        for (i, p) in world.players().iter().enumerate() {
            self.consider(Actor::player(
                i,
                p.at.map(i32::from),
                if i == slot { p.energy.into() } else { 0 },
                0,
            ));
        }
        for node in world.nodes().iter().filter(|n| visible(n.source.at)) {
            let s = &node.source;
            self.consider(Actor {
                kind: Kind::Node,
                id: s.id.into(),
                at: s.at.map(i32::from),
                value: node.remaining.into(),
                tag: match s.item {
                    camp::Item::Timber => 0,
                    camp::Item::Stone => 1,
                    camp::Item::Fruit => 2,
                    camp::Item::Board | camp::Item::Axe => continue,
                },
            });
        }
        for b in world.buildings().iter().filter(|b| visible(b.at)) {
            self.consider(Actor {
                kind: Kind::Building,
                id: b.id.into(),
                at: b.at.map(i32::from),
                value: 0,
                tag: match b.kind {
                    camp::Structure::Hearth => 0,
                    camp::Structure::Storehouse => 1,
                    camp::Structure::Cabin => 2,
                },
            });
        }
    }
}

pub(super) fn field_at(at: [i32; 2]) -> [i32; 2] {
    at.map(|x| x.div_euclid(frontier::M / SUBDIVISIONS))
}

fn arena_at([x, _, z]: [i64; 3]) -> io::Result<[i32; 2]> {
    let unit = |v: i64| {
        i32::try_from(v.div_euclid(i64::from(frontier::M / SUBDIVISIONS)))
            .map_err(|_| invalid("Arena position out of range"))
    };
    Ok([unit(x)?, unit(z)?])
}

impl View {
    pub(super) fn validate(&self, sub: Subscription) -> io::Result<()> {
        let owner = u64::from(sub.seat);
        let center = self
            .actors
            .iter()
            .find(|r| r.key() == (Kind::Player, owner))
            .ok_or_else(|| invalid("Missing observation owner"))?
            .at;
        let radius = match sub.game {
            Game::Emberford => FIELD_RADIUS,
            Game::Alder => CAMP_RADIUS,
        };
        for actor in &self.actors {
            let Actor {
                kind,
                id,
                value,
                tag,
                at,
            } = *actor;
            let valid = match (self.phase, kind) {
                (Phase::Encounter, Kind::Boss) => id == 1 && tag < 2,
                (Phase::Encounter, Kind::Player) => {
                    (1..=4).contains(&id) && value <= 100 && tag < 2
                }
                (_, Kind::Player) => {
                    (1..=4).contains(&id) && value <= 100 && (id == owner || value == 0) && tag == 0
                }
                (Phase::Settlement, Kind::Node) => {
                    (100..u64::from(camp::FIRST_BUILDING)).contains(&id) && value <= 32 && tag < 3
                }
                (Phase::Settlement, Kind::Building) => {
                    let start = u64::from(camp::FIRST_BUILDING);
                    (start..start + camp::MAX_BUILDINGS as u64).contains(&id)
                        && value == 0
                        && tag < 3
                }
                (Phase::Settlement | Phase::Encounter, _) => false,
                (_, Kind::Site) => id < frontier::MAX_SITES as u64 && value < 2 && tag < 8,
                (_, Kind::Animal) => id >= 1024 && value < 3 && (1..=3).contains(&tag),
                _ => false,
            };
            let bounds = match sub.game {
                Game::Emberford => {
                    let span = wilds::SIDE / (frontier::M / SUBDIVISIONS);
                    -wilds::RADIUS * span..(wilds::RADIUS + 1) * span
                }
                Game::Alder => 0..2 * i32::from(camp::SIDE),
            };
            if !valid
                || !at.iter().all(|v| bounds.contains(v))
                || actor.distance(center) > radius.pow(2)
            {
                return Err(invalid("Invalid actor for observation scope"));
            }
        }
        Ok(())
    }
}
