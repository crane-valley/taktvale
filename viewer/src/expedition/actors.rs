use crate::{gpu::Mode, math::*, mesh::*, play::Play, world::Stage};
use taktvale_action::room3::Room;

#[path = "actor_pose.rs"]
mod pose;
pub use pose::{Effort, Walker, capsule, fight, traveller};

pub fn actors(room: &Room, stage: &Stage, play: &Play, mode: Mode) -> Mesh {
    let mut m = Mesh::default();
    let state = play.state();
    let p = metres(state.body.feet().world(), stage.origin);
    let t = state.tick as f32 / 60.;
    for b in &room.scene().beacons {
        crate::sanctum::lantern(
            &mut m,
            metres(b.at, stage.origin),
            t,
            state.lit & (1 << (b.id - 1)) != 0,
        );
    }
    if mode == Mode::Contact {
        capsule(&mut m, p);
        for s in room.space().solids() {
            let hit = play
                .events()
                .is_some_and(|e| e.contacts.iter().any(|c| c.solid == s.id));
            let offset = V(0.014, 0.014, 0.014);
            m.outline(
                metres(s.min, stage.origin) - offset,
                metres(s.max, stage.origin) + offset,
                if hit { 0xff9239 } else { 0x57b2c7 },
                if hit { 0.038 } else { 0.014 },
            );
        }
        if let Some(events) = play.events() {
            for c in &events.contacts {
                let at = metres(c.at, stage.origin);
                let axis = match c.axis {
                    taktvale_action::space3::Axis::X => X,
                    taktvale_action::space3::Axis::Z => Z,
                    taktvale_action::space3::Axis::Y => Y,
                };
                let start = at + Y * 0.66;
                let end = start - axis * c.requested.signum() as f32 * 0.8;
                m.rod(start, end, 0.028, 0xffac36, WIRE);
                let tip = end - axis * c.requested.signum() as f32 * 0.21;
                m.taper(end, tip, [0.087, 0.], 6, 0xffac36, WIRE);
            }
        }
    } else {
        traveller(
            &mut m,
            &Walker {
                feet: p,
                time: t,
                lower: 0.,
                yaw: play.facing,
                stride: play.stride,
                air: state.body.support().is_none(),
                cloak: 0xdb4930,
                swing: 0.,
                blade_tip: None,
            },
        );
    }
    if stage.geometry.pond.is_some() {
        crate::lotus::drift(&mut m, t, room.complete(state));
    }
    if stage.original && room.complete(state) {
        for i in 0..6 {
            m.halo(
                V(4., 2.15, -11.5),
                X,
                Y,
                1.36 + 0.31 * (t + i as f32).sin(),
                0x80ffe8,
                GLOW,
            );
        }
    }
    m
}
