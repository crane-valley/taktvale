use crate::math::*;
use taktvale_action::{hunt::Aim, space3::Point};

pub(super) fn units(p: Point) -> V {
    metres(p, [0; 3])
}
pub(super) fn aim(d: Aim) -> V {
    V(d[0] as f32, 0., d[1] as f32).unit()
}
