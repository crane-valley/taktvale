use serde::Deserialize;
use taktvale_compound::*;

const MODEL: &[u8] = include_bytes!("../examples/ashwing.physics.json");
const STAND: &[u8] = include_bytes!("../examples/standing.json");
const LOW: &[u8] = include_bytes!("../examples/lowered.json");

#[derive(Deserialize)]
struct Request {
    pose: Pose,
    probes: Vec<Cast>,
    walks: Vec<Step>,
}
#[derive(Deserialize)]
struct Cast {
    id: String,
    probe: Probe,
}
#[derive(Deserialize)]
struct Step {
    id: String,
    walk: Walk,
}

impl Request {
    fn load(doc: &[u8]) -> Self {
        decode(doc).unwrap()
    }
    fn walk(&self, id: &str) -> Walk {
        self.walks.iter().find(|w| w.id == id).unwrap().walk
    }
    fn probe(&self, id: &str) -> Probe {
        self.probes.iter().find(|p| p.id == id).unwrap().probe
    }
    fn world(&self) -> World {
        let mut w = World::default();
        w.place("wyvern", &Rig::read(MODEL).unwrap(), &self.pose)
            .unwrap();
        w
    }
}

fn shifted(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}

#[test]
fn the_first_blocked_prefix_retains_all_sorted_keys() {
    let r = Request::load(STAND);
    let rig = Rig::read(MODEL).unwrap();
    let mut world = World::default();
    for id in ["west", "east"] {
        world.place(id, &rig, &r.pose).unwrap();
    }
    let move_to_leg = r.walk("into-leg");
    let control = r.world().walk(move_to_leg).unwrap();
    let step = world.walk(move_to_leg).unwrap();
    assert_eq!(step.feet, control.feet);
    assert_eq!(step.applied, control.applied);
    assert!(!step.stops.is_empty());
    assert_eq!(step.stops.len(), control.stops.len());
    for (stop, reference) in step.stops.iter().zip(&control.stops) {
        let expected: Vec<Key> = ["east", "west"]
            .into_iter()
            .flat_map(|id| {
                reference.blockers.iter().map(move |k| Key {
                    instance: id.into(),
                    shape: k.shape.clone(),
                })
            })
            .collect();
        assert_eq!(stop.axis, reference.axis);
        assert_eq!(stop.blockers, expected);
    }
}

#[test]
fn travel_under_the_belly_but_not_through_the_feet_or_face() {
    let r = Request::load(STAND);
    let w = r.world();
    assert_eq!(w.shapes().count(), 20);
    for id in ["under-belly", "between-legs"] {
        let step = r.walk(id);
        let t = w.walk(step).unwrap();
        assert_eq!(t.applied, step.delta);
        assert!(t.initial.is_empty() && t.stops.is_empty() && !t.trapped);
    }
    for (id, part, feet) in [
        ("into-leg", "front-left-foot", [-10404, 0, 7168]),
        ("into-mouth", "snout", [0, 0, 28610]),
    ] {
        let step = r.walk(id);
        let t = w.walk(step).unwrap();
        assert_eq!(t.feet, feet);
        assert_eq!(t.stops[0].blockers[0].shape, part);
        let next = w
            .walk(Walk {
                feet: t.feet,
                ..step
            })
            .unwrap();
        assert!(next.initial.is_empty());
        assert_eq!(next.applied, [0; 3]);
        let retreat = w
            .walk(Walk {
                feet: t.feet,
                delta: step.delta.map(|v| -v),
                ..step
            })
            .unwrap();
        assert_eq!(retreat.applied, step.delta.map(|v| -v));
    }
}

#[test]
fn descending_belly_handles_both_escape_and_entrapment() {
    let r = Request::load(LOW);
    let w = r.world();
    assert_eq!(w.shapes().count(), 18);
    for j in w.joint_pairs("wyvern").unwrap() {
        assert_eq!(j.parent_anchor, j.child_anchor, "joint {}", j.child);
    }
    let trial = r.walk("under-pressure");
    let pushed = w.walk(trial).unwrap();
    assert_eq!(pushed.initial[0].shape, "abdomen");
    assert_eq!(pushed.push, [7558, 0, 0]);
    assert!(!pushed.trapped);
    let clear = w
        .walk(Walk {
            feet: pushed.feet,
            ..trial
        })
        .unwrap();
    assert_eq!(clear.push, [0; 3]);
    let trapped = w.walk(r.walk("no-escape")).unwrap();
    assert!(trapped.trapped);
    assert_eq!(trapped.feet, trial.feet);
    assert_eq!(
        w.walk(r.walk("under-belly")).unwrap().stops[0].blockers[0].shape,
        "abdomen"
    );
}

#[test]
fn membrane_blocks_arrows_and_reports_cloth_while_travelers_pass() {
    let r = Request::load(STAND);
    let w = r.world();
    let probe = |s| w.probe(r.probe(s)).unwrap().contacts;
    assert!(probe("wing-traveler").is_empty());
    for (id, response) in [
        ("wing-arrow", Response::Block),
        ("wing-cloak", Response::Overlap),
    ] {
        let contacts = probe(id);
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].key.shape, "wing-right-web");
        assert_eq!(contacts[0].response, response);
    }
    let hits = probe("headshot");
    assert_eq!(
        hits.iter()
            .map(|h| h.key.shape.as_str())
            .collect::<Vec<_>>(),
        ["brow", "snout"]
    );
    assert!(hits.iter().all(|h| h.part == "head"));
    let rig = Rig::read(MODEL).unwrap();
    assert_eq!(
        rig.part("head").unwrap().damage(None, 42).unwrap().amount,
        84
    );
    assert_eq!(probe("tail-whip")[0].key.shape, "tail-1-hull");
}

#[test]
fn disabling_and_breaking_invalidate_membership_without_changing_other_actors() {
    let mut r = Request::load(STAND);
    let rig = Rig::read(MODEL).unwrap();
    let mut w = r.world();
    let cast = r.probe("horn-strike");
    let keys = w.probe(cast).unwrap().contacts;
    let horn = rig.part(&keys[0].part).unwrap();
    let d = horn.damage(horn.break_hp, 40).unwrap();
    assert_eq!(d.remaining, Some(50));
    assert!(horn.damage(d.remaining, 35).unwrap().broke);
    assert!(horn.damage(Some(0), 10).is_err());
    w.place("other", &rig, &r.pose).unwrap();
    r.pose.broken_parts.push(horn.id.clone());
    r.pose.disabled_shapes.push("tail-1-hull".into());
    w.place("wyvern", &rig, &r.pose).unwrap();
    for c in [cast, r.probe("tail-whip")] {
        let hits = w.probe(c).unwrap().contacts;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key.instance, "other");
    }
    assert!(w.remove("other"));
    assert!(w.probe(cast).unwrap().contacts.is_empty());
    assert!(!w.probe(r.probe("headshot")).unwrap().contacts.is_empty());
    assert!(w.remove("wyvern"));
    assert!(!w.remove("wyvern"));
    assert_eq!(w.occupied_cells(), 0);
}

#[test]
fn invariant_at_far_origins_and_signed_region_seams() {
    let rig = Rig::read(MODEL).unwrap();
    for doc in [STAND, LOW] {
        let r = Request::load(doc);
        let baseline = r.world();
        let mut w = World::default();
        let far = WORLD_LIMIT - REGION;
        for origin in [
            [0; 3],
            [1, -1, 1],
            [-REGION, -1, REGION - 1],
            [REGION, REGION, -REGION],
            [-far; 3],
            [far; 3],
            [far - 1, -far + 1, far - 3],
            [-far, far, -far + 1],
        ] {
            let mut pose = r.pose.clone();
            for b in &mut pose.bones {
                b.position = shifted(b.position, origin);
            }
            w.place("wyvern", &rig, &pose).unwrap();
            for cast in &r.probes {
                let mut p = cast.probe;
                p.a = shifted(p.a, origin);
                p.b = shifted(p.b, origin);
                let actual = w.probe(p).unwrap();
                let expected = baseline.probe(cast.probe).unwrap();
                assert_eq!(actual.contacts, expected.contacts, "{} {origin:?}", cast.id);
                assert_eq!(actual.exact_tests, expected.exact_tests);
            }
            for step in &r.walks {
                let mut walk = step.walk;
                walk.feet = shifted(walk.feet, origin);
                let mut expected = baseline.walk(step.walk).unwrap();
                expected.feet = shifted(expected.feet, origin);
                assert_eq!(expected, w.walk(walk).unwrap(), "{} {origin:?}", step.id);
            }
        }
    }
}

#[test]
fn positions_keep_one_unit_resolution_and_reject_wraparound() {
    let p = Position::split([-1, -REGION, -REGION - 1]).unwrap();
    assert_eq!(p.region, [-1, -1, -2]);
    assert_eq!(p.local, [REGION as u32 - 1, 0, REGION as u32 - 1]);
    let edge = Position::split([-WORLD_LIMIT, 0, WORLD_LIMIT - 1]).unwrap();
    assert_eq!(edge.region, [i32::MIN, 0, i32::MAX]);
    assert_eq!(edge.world().unwrap(), [-WORLD_LIMIT, 0, WORLD_LIMIT - 1]);
    let next = Position::split([-WORLD_LIMIT + 1, 1, WORLD_LIMIT - 2]).unwrap();
    let step = next.relative_to(edge).unwrap();
    assert_eq!(step, Displacement([1, 1, -1]));
    assert_eq!(edge.translated(step).unwrap(), next);
    let opposite = Position::split([WORLD_LIMIT - 1, 0, -WORLD_LIMIT]).unwrap();
    let span = opposite.relative_to(edge).unwrap();
    assert_eq!(span.0[0], 2 * WORLD_LIMIT - 1);
    assert_eq!(edge.translated(span).unwrap(), opposite);
    for d in [[-1, 0, 0], [0, 0, 1], [i64::MIN, 0, 0], [0, 0, i64::MAX]] {
        assert!(edge.translated(Displacement(d)).is_err());
    }
    let seam = Position::split([-1, -REGION, REGION - 1]).unwrap();
    let moved = seam.translated(Displacement([1, -1, 1])).unwrap();
    assert_eq!(moved.region, [0, -2, 1]);
    assert_eq!(moved.local, [0, REGION as u32 - 1, 0]);
    assert!(
        Position {
            region: [0; 3],
            local: [REGION as u32; 3]
        }
        .world()
        .is_err()
    );
    for bad in [WORLD_LIMIT, -WORLD_LIMIT - 1, i64::MAX, i64::MIN] {
        assert!(Position::split([bad; 3]).is_err());
    }
}

#[test]
fn invalid_poses_are_atomic_and_clear_old_cells_on_success() {
    let r = Request::load(STAND);
    let rig = Rig::read(MODEL).unwrap();
    let q = r.probe("headshot");
    let mut w = r.world();
    let before = w.probe(q).unwrap();
    for i in 0..9 {
        let mut p = r.pose.clone();
        match i {
            0 => p.bones[2].position[2] = WORLD_LIMIT - 1,
            1 => p.bones[2].rotation = Rotation([0; 4]),
            2 => p.bones[3] = p.bones[2].clone(),
            3 => p.broken_parts.push("head".into()),
            4 => p.disabled_shapes.push("missing".into()),
            5 => p.model = "another".into(),
            6 => p.bones[3].position[0] = i64::MIN,
            7 => p.version = 9,
            _ => p.bones[0].rotation = Rotation([i32::MIN; 4]),
        }
        assert!(w.place("wyvern", &rig, &p).is_err());
        assert_eq!(w.probe(q).unwrap(), before);
    }
    let mut p = r.pose;
    for bone in &mut p.bones {
        bone.position[2] += REGION * 10000;
    }
    w.place("wyvern", &rig, &p).unwrap();
    assert_eq!(w.probe(q).unwrap().candidates, 0);
}

#[test]
fn authoring_and_pose_order_do_not_break_ties() {
    let r = Request::load(STAND);
    let mut data: Asset = decode(MODEL).unwrap();
    let mut p = r.pose.clone();
    data.bodies.reverse();
    data.parts.reverse();
    data.materials.reverse();
    data.joints.reverse();
    p.bones.reverse();
    for b in &mut data.bodies {
        b.shapes.reverse();
    }
    let mut a = World::default();
    let mut b = World::default();
    let rig = Rig::read(MODEL).unwrap();
    let other = Rig::compile(data).unwrap();
    for id in ["first", "second"] {
        a.place(id, &rig, &r.pose).unwrap();
    }
    for id in ["second", "first"] {
        b.place(id, &other, &p).unwrap();
    }
    for trial in r.probes {
        assert_eq!(a.probe(trial.probe).unwrap(), b.probe(trial.probe).unwrap());
    }
    for trial in r.walks {
        assert_eq!(a.walk(trial.walk).unwrap(), b.walk(trial.walk).unwrap());
    }
}

#[test]
fn invalid_assets_are_rejected_before_placement() {
    let data: Asset = decode(MODEL).unwrap();
    for i in 0..18 {
        let mut a = data.clone();
        match i {
            0 => a.bodies[0].mass.grams = 0,
            1 => a.bodies[0].mass.inertia_g_cm2 = [1, u64::MAX, 1],
            2 => a.parts[0].damage_permille = 10001,
            3 => a.bodies[1].bone = a.bodies[0].bone.clone(),
            4 => a.bodies[0].shapes[0].center[0] = i64::MAX,
            5 => {
                a.bodies[0].shapes[0].geometry = Geometry::Convex {
                    points: vec![[0; 3]; 4],
                }
            }
            6 => {
                a.bodies[0].shapes[0].geometry = Geometry::Convex {
                    points: vec![[0; 3], [1, 0, 0], [0, 1, 0], [1, 1, 0]],
                }
            }
            7 => {
                a.bodies[0].shapes[0].geometry = Geometry::Box {
                    half_extents: [0, 1, 1],
                }
            }
            8 => a.bodies[0].shapes[0].geometry = Geometry::Sphere { radius: i64::MIN },
            9 => {
                a.bodies[0].shapes[0].geometry = Geometry::Capsule {
                    half_length: i64::MIN,
                    radius: 2,
                }
            }
            10 => a.joints[0].parent = a.joints[1].child.clone(),
            11 => a.joints[0].lower_deg[1] = 181,
            12 => a.bodies[1].shapes[0].id = a.bodies[0].shapes[0].id.clone(),
            13 => a.bodies[0].shapes[0].material = "absent".into(),
            14 => a.bodies[0].shapes[0].part = "unknown".into(),
            15 => a.bodies[0].shapes[0].rotation = Rotation([0; 4]),
            16 => a.materials[1].restitution_permille = 1001,
            _ => a.bodies[0].shapes[0].channels = Channels::default(),
        }
        assert!(Rig::compile(a).is_err(), "accepted case {i}");
    }
    for change in [r#""version":1,"x":0,"#, r#""version":1,"version":1,"#] {
        let edited = std::str::from_utf8(MODEL)
            .unwrap()
            .replace(r#""version": 1,"#, change);
        assert!(Rig::read(edited.as_bytes()).is_err());
    }
    assert!(Rig::read(&vec![0; MAX_BYTES + 1]).is_err());
}
