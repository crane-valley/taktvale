//! Rules 2. The host poses a movement rig before testing weapon contacts.
use super::{Aim, Body, Boss, Error, Hunt, METRE, Point, Zones};
use crate::space3::{HEIGHT, RADIUS};
use taktvale_compound::{Bone, EmbeddedRig, Pose, Rotation, Walk, World};

pub const ASSET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bellback.tvcp"));
const _: () = assert!(METRE == taktvale_compound::METRE);
const _: () = assert!(crate::space3::REGION == taktvale_compound::REGION);
const _: () = assert!(crate::space3::LIMIT == taktvale_compound::WORLD_LIMIT);
/// Movement and presentation share one immutable collision rig.
pub static RIG: EmbeddedRig = EmbeddedRig::new(ASSET);

// Use the well-conditioned half-angle expression at either pole. Local +Z
// faces the target. Boss directions have components bounded by one metre.
fn facing([x, z]: Aim) -> Rotation {
    let length = (x * x + z * z).isqrt();
    let (sin, cos) = if z >= 0 {
        (x, length + z)
    } else {
        (length - z, x)
    };
    Rotation([0, sin as i32, 0, cos as i32])
}

pub fn traveler(feet: Point) -> Walk {
    Walk {
        feet,
        radius: RADIUS,
        height: HEIGHT,
        delta: [0; 3],
        escape: 4 * METRE,
    }
}

// This cache is derived entirely from committed or proposed pose inputs.
// It is never serialized. Branches share the frozen pose until one moves.
pub(super) struct Obstacle {
    key: (Aim, Zones),
    pub(super) world: World,
}

impl Hunt {
    fn obstacle_pose((aim, zones): (Aim, Zones)) -> Pose {
        let rotation = facing(aim);
        Pose {
            version: 1,
            model: "bellback".into(),
            bones: vec![
                Bone {
                    id: "shell".into(),
                    position: zones.shell.at,
                    rotation,
                },
                Bone {
                    id: "crown".into(),
                    position: zones.crown.at,
                    rotation,
                },
            ],
            broken_parts: vec![],
            disabled_shapes: vec![],
        }
    }

    /// Reconstruct the pose used by the last committed input. A legacy
    /// journal can inspect this pose without changing its movement rules.
    pub fn guardian_pose(&self) -> Pose {
        let boss = self.state.boss;
        Self::obstacle_pose((
            boss.aim,
            self.zones(boss, self.state.tick.saturating_sub(1)),
        ))
    }

    pub(super) fn prepare_guardian(&mut self, boss: Boss, tick: u32) -> Result<(), Error> {
        let key = (boss.aim, self.zones(boss, tick));
        if self.guardian.as_ref().is_some_and(|old| old.key == key) {
            return Ok(());
        }
        let mut world = World::default();
        let rig = RIG.get().map_err(|_| Error::Motion)?;
        world
            .place("guardian", rig, &Self::obstacle_pose(key))
            .map_err(|_| Error::Motion)?;
        self.guardian = Some(std::sync::Arc::new(Obstacle { key, world }));
        Ok(())
    }

    pub(super) fn move_against_guardian(
        &self,
        world: &World,
        before: Body,
        intended: Body,
    ) -> Result<Body, Error> {
        let feet = before.feet().world();
        let goal = intended.feet().world();
        let mut walk = traveler(feet);
        walk.delta = std::array::from_fn(|i| goal[i] - feet[i]);
        let result = world.walk(walk).map_err(|_| Error::Motion)?;
        if result.trapped {
            return Err(Error::Motion);
        }
        self.space
            .after_obstacle(intended, result.feet)
            .map_err(|_| Error::Motion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_two_binds_the_reviewed_shape_data() {
        use sha2::{Digest, Sha256};
        let source = include_bytes!("bellback.physics.json");
        let original = taktvale_compound::Rig::read_json(source).unwrap();
        assert_eq!(ASSET, original.cook());
        let loaded = RIG.get().unwrap();
        assert_eq!(
            serde_json::to_vec(original.asset()).unwrap(),
            serde_json::to_vec(loaded.asset()).unwrap()
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(source)),
            "26e16b5bf9c1633620e376655141d21e99c3b0be6bd4e9ec7e6604c904be7d20"
        );
    }

    fn lowered() -> Hunt {
        let mut h = Hunt::read(super::super::SAMPLE.as_bytes()).unwrap();
        h.state.tick = 100;
        h.state.boss.cast = Some(super::super::Cast {
            start: 0,
            index: 0,
            mark: [0; 3],
            hit: 0,
        });
        h
    }

    #[test]
    fn standing_on_the_lip_keeps_jump_velocity_and_allows_sliding() {
        use super::super::{Button, Command, Orders};
        let mut h = lowered();
        let lip = 8140 + 3910 + 3510 + RADIUS;
        h.state.members[0].body = h.space.spawn([0, 0, lip]).unwrap();
        let mut input = Orders::default();
        input.commands[0] = Command {
            x: 0,
            z: -1,
            button: Button::Jump,
        };
        let event = h.step(input).unwrap();
        let p = h.state.members[0].body;
        assert_eq!(event.starts[0], Some(Button::Jump));
        assert_eq!(p.feet().world(), [0, 640, lip]);
        assert_eq!(p.vertical(), 640);
        assert_eq!(p.support(), None);
        input.commands[0] = Command {
            x: 1,
            z: -1,
            button: Button::Wait,
        };
        h.step(input).unwrap();
        let p = h.state.members[0].body;
        assert_eq!(p.feet().world(), [271, 1248, lip]);
        assert_eq!(p.vertical(), 608);
    }

    #[test]
    fn a_forked_hunt_keeps_the_original_frozen_pose() {
        let mut original = lowered();
        let mut boss = original.state.boss;
        original
            .prepare_guardian(boss, original.state.tick)
            .unwrap();
        let mut branch = original.clone();
        let old = original.guardian.as_ref().unwrap();
        assert!(std::sync::Arc::ptr_eq(
            old,
            branch.guardian.as_ref().unwrap()
        ));
        boss.at[0] += 10 * METRE;
        branch.prepare_guardian(boss, branch.state.tick).unwrap();
        let moved = branch.guardian.as_ref().unwrap();
        let probe = traveler([0, 0, 12000]).capsule().unwrap();
        assert!(moved.world.probe(probe).unwrap().contacts.is_empty());
        assert!(!old.world.probe(probe).unwrap().contacts.is_empty());
    }

    #[test]
    fn moving_the_guardian_does_not_leave_a_ghost_blocker() {
        let mut h = lowered();
        let mut boss = h.state.boss;
        let probe = traveler([0, 0, 12000]).capsule().unwrap();
        for (at, blocked) in [([0; 3], true), ([10 * METRE, 0, 0], false), ([0; 3], true)] {
            boss.at = at;
            h.prepare_guardian(boss, h.state.tick).unwrap();
            let world = &h.guardian.as_ref().unwrap().world;
            assert_eq!(
                !world
                    .walk(traveler([0, 0, 12000]))
                    .unwrap()
                    .initial
                    .is_empty(),
                blocked
            );
            assert_eq!(!world.probe(probe).unwrap().contacts.is_empty(), blocked);
        }
    }

    #[test]
    fn arena_corners_and_turns_keep_the_corrected_body_on_the_floor() {
        let mut h = lowered();
        for x in [-1, 1] {
            for z in [-1, 1] {
                let at = [10 * METRE * x, 0, 10 * METRE * z];
                for aim in [
                    [x * METRE, 0],
                    [0, z * METRE],
                    [2896 * x, 2896 * z],
                    [-2896 * x, -2896 * z],
                ] {
                    let boss = Boss {
                        at,
                        aim,
                        ..h.state.boss
                    };
                    h.prepare_guardian(boss, h.state.tick).unwrap();
                    let world = &h.guardian.as_ref().unwrap().world;
                    for r in [0, 4096, 8140, 12000, 16485, 17000] {
                        let point = super::super::base(at, aim, 0, 0, r);
                        let p = h.space.spawn(point).unwrap();
                        let corrected = h.move_against_guardian(world, p, p).unwrap();
                        assert_eq!(corrected.support(), Some(1));
                        assert_eq!(corrected.feet().world()[1], 0);
                        let again = h
                            .move_against_guardian(world, corrected, corrected)
                            .unwrap();
                        assert_eq!(again, corrected);
                    }
                }
            }
        }
    }

    #[test]
    fn orientation_faces_along_both_sides_of_the_back_pole() {
        let mut h = Hunt::read(super::super::SAMPLE.as_bytes()).unwrap();
        for d in [
            [0, 4096],
            [4096, 0],
            [0, -4096],
            [-4096, 0],
            [-1, -4096],
            [1, -4096],
        ] {
            let boss = Boss {
                aim: d,
                ..h.state.boss
            };
            h.prepare_guardian(boss, 0).unwrap();
            let w = &h.guardian.as_ref().unwrap().world;
            let center = h.zones(boss, 0).crown.at;
            let chin = w.shapes().find(|s| s.key.shape == "chin").unwrap();
            for (i, v) in [(0, d[0]), (2, d[1])] {
                let middle = (chin.bounds.min[i] + chin.bounds.max[i]) / 2;
                assert!((middle - center[i] - 2770 * v / METRE).abs() <= 1);
            }
        }
    }
}
