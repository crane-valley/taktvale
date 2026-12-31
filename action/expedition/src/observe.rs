use crate::{
    frontier::{self, Game, M, Stage},
    wilds,
};
use std::io;
use taktvale_host::{
    invalid,
    replication::{Actor, Kind, Phase, Scene, Scope, Selection},
};

const SUBDIVISIONS: i32 = 8;
const UNIT: i32 = M / SUBDIVISIONS;
const SPAN: i32 = wilds::SIDE / UNIT;

pub static SCOPE: Scope = Scope {
    wire: 1,
    phases: &[
        Phase::Explore,
        Phase::Encounter,
        Phase::Return,
        Phase::Won,
        Phase::Frozen,
    ],
    radius: (24 * SUBDIVISIONS) as u64,
    bounds: -wilds::RADIUS * SPAN..(wilds::RADIUS + 1) * SPAN,
    allows,
};

fn allows(phase: Phase, actor: &Actor, owner: u64) -> bool {
    let &Actor { id, value, tag, .. } = actor;
    match (phase, actor.kind) {
        (Phase::Encounter, Kind::Boss) => id == 1 && tag < 2,
        (Phase::Encounter, Kind::Player) => (1..=4).contains(&id) && value <= 100 && tag < 2,
        (Phase::Encounter, _) => false,
        (_, Kind::Player) => {
            (1..=4).contains(&id) && value <= 100 && (id == owner || value == 0) && tag == 0
        }
        (_, Kind::Site) => id < frontier::MAX_SITES as u64 && value < 2 && tag < 8,
        (_, Kind::Animal) => id >= 1024 && value < 3 && (1..=3).contains(&tag),
        _ => false,
    }
}

impl Scene for Game {
    fn scope(&self) -> &'static Scope {
        &SCOPE
    }

    fn show(&self, slot: usize, view: &mut Selection) -> io::Result<(u64, Phase)> {
        let state = self.state();
        let tick = state.tick.into();
        let phase = match state.stage {
            Stage::Explore => Phase::Explore,
            Stage::Return => Phase::Return,
            Stage::Won => Phase::Won,
            Stage::Frozen => Phase::Frozen,
            Stage::Encounter => {
                let arena = self.hunt().state();
                view.center(arena_at(arena.members[slot].body.feet().world())?);
                for (i, p) in arena.members.iter().enumerate() {
                    view.consider(Actor::player(
                        i,
                        arena_at(p.body.feet().world())?,
                        p.hp.into(),
                        p.swing.is_some().into(),
                    ));
                }
                view.consider(Actor {
                    kind: Kind::Boss,
                    id: 1,
                    at: arena_at(arena.boss.at)?,
                    value: arena.boss.hp,
                    tag: arena.boss.cast.is_some().into(),
                });
                return Ok((tick, Phase::Encounter));
            }
        };
        view.center(field_at(state.team[slot].at));
        for (i, p) in state.team.iter().enumerate() {
            view.consider(Actor::player(
                i,
                field_at(p.at),
                if i == slot { p.warmth.into() } else { 0 },
                0,
            ));
        }
        let world = self.wildlife();
        for (i, site) in self.mission().land.sites.iter().enumerate() {
            use frontier::Kind::*;
            view.consider(Actor {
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
                view.consider(Actor {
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
        Ok((tick, phase))
    }
}

fn field_at(at: [i32; 2]) -> [i32; 2] {
    at.map(|x| x.div_euclid(UNIT))
}

fn arena_at([x, _, z]: [i64; 3]) -> io::Result<[i32; 2]> {
    let unit = |v: i64| {
        i32::try_from(v.div_euclid(UNIT.into())).map_err(|_| invalid("Arena position out of range"))
    };
    Ok([unit(x)?, unit(z)?])
}

#[test]
fn negative_coordinates_use_the_quantized_grid() {
    assert_eq!(field_at([-1, 511]), [-1, 0]);
    assert_eq!(field_at([-512, 512]), [-1, 1]);
    assert_eq!(field_at([-513, 513]), [-2, 1]);
}

#[test]
fn a_view_shows_the_warmth_of_another_player_only_in_a_fight() {
    let cold = Actor::player(1, [0, 0], 0, 0);
    let warm = Actor { value: 70, ..cold };
    let boss = Actor {
        kind: Kind::Boss,
        ..cold
    };
    for phase in [Phase::Explore, Phase::Return, Phase::Won, Phase::Frozen] {
        assert!(allows(phase, &cold, 1));
        assert!(allows(phase, &warm, 2));
        assert!(!allows(phase, &warm, 1));
        assert!(!allows(phase, &boss, 1));
    }
    assert!(allows(Phase::Encounter, &warm, 1));
}
