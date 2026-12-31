use crate::{Camp, FIRST_BUILDING, Item, MAX_BUILDINGS, Mode, SIDE, Structure, chunk};
use std::io;
use taktvale_host::replication::{Actor, Kind, Phase, Scene, Scope, Selection};

pub static SCOPE: Scope = Scope {
    wire: 2,
    phases: &[Phase::Settlement],
    radius: 24,
    bounds: 0..2 * SIDE as i32,
    allows,
};

pub struct Snapshot<'a> {
    pub camp: &'a Camp,
    pub cursor: u64,
}

fn allows(_: Phase, actor: &Actor, owner: u64) -> bool {
    let &Actor { id, value, tag, .. } = actor;
    let first = u64::from(FIRST_BUILDING);
    match actor.kind {
        Kind::Player => {
            (1..=4).contains(&id) && value <= 100 && (id == owner || value == 0) && tag == 0
        }
        Kind::Node => (100..first).contains(&id) && value <= 32 && tag < 3,
        Kind::Building => {
            (first..first + MAX_BUILDINGS as u64).contains(&id) && value == 0 && tag < 3
        }
        _ => false,
    }
}

impl Scene for Snapshot<'_> {
    fn scope(&self) -> &'static Scope {
        &SCOPE
    }

    fn show(&self, slot: usize, view: &mut Selection) -> io::Result<(u64, Phase)> {
        let world = self.camp;
        view.center(world.players()[slot].at.map(i32::from));
        let visible = |at| {
            !matches!(
                world.regions()[chunk(at) as usize].mode,
                Mode::Unloaded | Mode::Sleep
            )
        };
        for (i, p) in world.players().iter().enumerate() {
            view.consider(Actor::player(
                i,
                p.at.map(i32::from),
                if i == slot { p.energy.into() } else { 0 },
                0,
            ));
        }
        for node in world.nodes().iter().filter(|n| visible(n.source.at)) {
            let s = &node.source;
            view.consider(Actor {
                kind: Kind::Node,
                id: s.id.into(),
                at: s.at.map(i32::from),
                value: node.remaining.into(),
                tag: match s.item {
                    Item::Timber => 0,
                    Item::Stone => 1,
                    Item::Fruit => 2,
                    Item::Board | Item::Axe => continue,
                },
            });
        }
        for b in world.buildings().iter().filter(|b| visible(b.at)) {
            view.consider(Actor {
                kind: Kind::Building,
                id: b.id.into(),
                at: b.at.map(i32::from),
                value: 0,
                tag: match b.kind {
                    Structure::Hearth => 0,
                    Structure::Storehouse => 1,
                    Structure::Cabin => 2,
                },
            });
        }
        Ok((self.cursor, Phase::Settlement))
    }
}

#[test]
fn a_view_cannot_show_the_energy_of_another_player() {
    let other = Actor::player(1, [0, 0], 0, 0);
    let allowed = |actor, owner| allows(Phase::Settlement, &actor, owner);
    assert!(allowed(other, 1));
    assert!(allowed(Actor { value: 70, ..other }, 2));
    assert!(!allowed(Actor { value: 70, ..other }, 1));
    assert!(!allowed(Actor { tag: 255, ..other }, 1));
    let kind = Kind::Boss;
    assert!(!allowed(Actor { kind, ..other }, 1));
}
