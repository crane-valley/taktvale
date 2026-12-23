//! Settlement locations shared by the game, camera planner and still captures.
use crate::{
    director::Anchors,
    math::{V, Y, Z},
};
use taktvale_action::camp::{Camp, Cell};

pub fn position([x, z]: Cell) -> V {
    on((f32::from(x) - 256.) * 0.25, (f32::from(z) - 256.) * 0.25)
}

pub(super) fn height(x: f32, z: f32) -> f32 {
    let edge = ((x.abs().max(z.abs()) - 65.) * 0.18).clamp(0., 1.);
    let rise = ((x * x + z * z).sqrt() * 0.054 - 0.31).clamp(0., 1.);
    let hills = (x * 0.131 + 0.54 * (z * 0.23).cos()).sin() * 1.22
        + (z * 0.14).sin() * 1.25
        + (x * 0.26 + z * 0.17).cos() * 0.49
        + (x * 0.45 - z * 0.31).sin() * 0.16;
    rise * (hills + 0.99) - edge * 11.
}
pub(crate) fn on(x: f32, z: f32) -> V {
    V(x, height(x, z), z)
}

pub fn hub() -> V {
    on(-4.96, -8.3) + Y * 3.41 + Z * 1.23
}

pub(crate) fn anchors(c: &Camp) -> Anchors {
    let mut a = Anchors::from([
        ("origin".to_owned(), V::default()),
        ("mill".to_owned(), hub()),
    ]);
    for player in c.players() {
        a.insert(format!("p{}", player.id), position(player.at));
    }
    for node in c.nodes() {
        a.insert(format!("node{}", node.source.id), position(node.source.at));
    }
    for b in c.buildings() {
        a.insert(format!("building{}", b.id), position(b.at));
    }
    a
}
