use super::*;
use crate::publication::faults;
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

fn mission() -> Mission {
    Mission::read(SAMPLE.as_bytes()).unwrap()
}
fn edit(change: impl FnOnce(&mut Value)) -> io::Result<Mission> {
    let mut plan: Value = serde_json::from_str(SAMPLE).unwrap();
    change(&mut plan);
    Mission::read(&serde_json::to_vec(&plan).unwrap())
}
fn snapshot(mission: &Mission, stop: u32) -> Record<'_> {
    let mut r = Record::new(mission).unwrap();
    r.advance_to(stop).unwrap();
    r
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("taktvale-cross-{}-{n}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn world(&self) -> PathBuf {
        self.0.join("world")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn crossing_arbitrates_once_and_follows_both_sides() {
    let mission = mission();
    let mut r = Record::new(&mission).unwrap();
    let mut paths = Vec::new();
    let mut claims = Vec::new();
    let mut hit = vec![];
    let mut arrival = None;
    while r.tick() < mission.ticks() {
        let before = r.state();
        let f = r.advance().unwrap().frame;
        assert_eq!(before.tick, f.tick);
        assert_eq!(f.after.tick, f.tick + 1);
        let moved: i64 = before
            .creature
            .into_iter()
            .zip(f.after.creature)
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(moved <= space3::MAX_GROUNDED_TRAVEL);
        if matches!(f.ai, Decision::Searching) {
            assert_eq!(moved, 0);
        }
        if let Decision::Planned {
            steps,
            ref waypoints,
        } = f.ai
        {
            assert_eq!(waypoints.first(), Some(&before.creature));
            assert_eq!(waypoints.last(), Some(&mission.plan.goal));
            paths.push((
                f.tick,
                steps,
                waypoints.iter().map(|p| p[2]).min().unwrap(),
                waypoints.iter().map(|p| p[2]).max().unwrap(),
            ));
        }
        for item in f.commands {
            match item.outcome {
                Outcome::Committed {
                    solid,
                    revision,
                    timber,
                    invalidated,
                    rebuilt,
                    ..
                } => {
                    assert_eq!(invalidated, before.request);
                    assert_eq!(f.after.pending.unwrap().slices, 1);
                    assert_eq!(f.after.terrain.scope.revision, revision);
                    assert_eq!(
                        rebuilt.iter().map(|t| (t.x, t.z)).collect::<Vec<_>>(),
                        [(-1, 0), (0, 0)]
                    );
                    claims.push((f.tick, item.seat, solid, timber));
                }
                Outcome::Travel { contact: Some(h) } => hit.push((item.seat, h.solid, h.at[0])),
                Outcome::MissingTimber => assert_eq!((item.seat, f.tick), (3, 1)),
                Outcome::Claimed => assert!([(2, 7), (4, 33)].contains(&(item.seat, f.tick))),
                Outcome::Travel { contact: None } => {}
                _ => panic!("Unexpected result: {item:?}"),
            }
        }
        if f.after.arrived {
            arrival.get_or_insert(f.tick);
        }
    }
    assert_eq!(claims, [(7, 1, 11, 5), (33, 3, 14, 2)]);
    assert_eq!(
        paths,
        [
            (3, 7, 14336, 14336),
            (28, 11, 6144, 14336),
            (50, 11, 14336, 22528)
        ]
    );
    assert_eq!(arrival, Some(172));
    assert!(hit.contains(&(1, 11, -1792)));
    assert!(hit.contains(&(2, 11, 1792)));
    assert!(hit.contains(&(4, 14, -3584)));
    assert_eq!(
        r.state().supplies,
        Supplies {
            felled_by: Some(1),
            built_by: Some(3),
            timber: 2,
            revision: 2
        }
    );
    assert_eq!(
        r.summary()["solids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [1, 11, 14]
    );
    assert!(r.advance().is_err());
}

#[test]
fn claims_never_partially_change_collision_or_spend_twice() {
    let occupied = edit(|v| v["players"][3] = json!([0, 0, 14336])).unwrap();
    let mut r = snapshot(&occupied, 7);
    let old = r.state();
    let f = r.advance().unwrap().frame;
    assert_eq!(f.commands.len(), 2);
    assert!(f.commands.iter().all(|c| c.outcome == Outcome::Occupied));
    assert_eq!(f.after.terrain, old.terrain);
    assert_eq!(f.after.request, old.request);
    assert_eq!(f.after.supplies, old.supplies);
    let expensive = edit(|v| v["cost"] = json!(6)).unwrap();
    let mut r = snapshot(&expensive, 33);
    assert!(
        r.advance()
            .unwrap()
            .frame
            .commands
            .iter()
            .all(|c| c.outcome == Outcome::MissingTimber)
    );
    assert_eq!(r.state().supplies.timber, 5);
    assert_eq!(r.state().terrain.scope.revision, 1);
    let far = edit(|v| v["players"][0] = json!([-28000, 0, 19456])).unwrap();
    let mut r = snapshot(&far, 7);
    let f = r.advance().unwrap().frame;
    assert_eq!(f.commands[0].outcome, Outcome::TooFar);
    assert_eq!(f.after.supplies.felled_by, Some(2));
}

#[test]
fn no_route_and_expired_work_keep_the_last_safe_position() {
    let closed = edit(|v| {
        v["log"]["min"][2] = json!(0);
        v["log"]["max"][2] = json!(32768);
        v["shelter"]["min"][0] = json!(-12000);
        v["shelter"]["max"][0] = json!(-9500);
        v["orders"] = json!([{"tick":7,"seat":1,"action":"fell"}]);
    })
    .unwrap();
    let mut r = snapshot(&closed, 7);
    let stop = r.state().creature;
    r.advance_to(100).unwrap();
    assert!(matches!(
        r.advance().unwrap().frame.ai,
        Decision::Unreachable
    ));
    assert_eq!(r.state().creature, stop);
    let bounded = edit(|v| v["budget"]["expansions"] = json!(2)).unwrap();
    let mut r = snapshot(&bounded, 0);
    assert!(matches!(
        r.advance().unwrap().frame.ai,
        Decision::Limited {
            reason: navigation::Failure::ExpansionLimit
        }
    ));
    r.advance_to(180).unwrap();
    assert_eq!(r.state().creature, bounded.plan.start);
    assert!(!r.state().arrived);
}

#[test]
fn command_ids_are_unique_and_schedule_order_is_canonical() {
    let m = mission();
    let reordered = edit(|v| v["orders"].as_array_mut().unwrap().reverse()).unwrap();
    assert_eq!(m.identity(), reordered.identity());
    assert_eq!(
        snapshot(&m, 180).digest(),
        snapshot(&reordered, 180).digest()
    );
    for bad in [
        json!({"seat":1,"tick":10,"action":"wait"}),
        json!({"seat":0,"tick":0,"action":"east"}),
        json!({"seat":5,"tick":0,"action":"west"}),
        json!({"seat":3,"tick":0,"action":"fall"}),
        json!({"seat":4,"tick":179,"action":"east","count":2}),
        json!({"seat":1,"tick":0,"action":"fell","count":2}),
        json!({"seat":3,"tick":4294967295u32,"action":"south"}),
    ] {
        assert!(edit(|v| v["orders"].as_array_mut().unwrap().push(bad)).is_err())
    }
    for key in ["tree", "log", "shelter"] {
        assert!(edit(|v| v[key]["id"] = json!(1)).is_err());
    }
    assert!(edit(|v| v["origin"]["x"] = json!(i64::MAX)).is_err());
    assert!(edit(|v| v["extent"] = json!([9, 9])).is_err());
    assert!(edit(|v| v["start"][1] = json!(10)).is_err());
    assert!(edit(|v| v["players"][2][0] = json!(i64::MIN)).is_err());
    assert!(edit(|v| v["shelter"]["max"][2] = json!(8300)).is_err());
    assert!(Mission::read(&vec![b' '; MAX_BYTES + 1]).is_err());
}

#[test]
fn first_difference_reports_commands_decisions_and_length() {
    let m = mission();
    let a = edit(|p| p["orders"][1]["action"] = json!("wait")).unwrap();
    let diff = compare(&m, &a).unwrap();
    assert_eq!(diff["first_difference"]["tick"], 7);
    assert_eq!(diff["first_difference"]["phase"], "commands");
    assert_eq!(diff["first_difference"]["left_seats"], json!([1, 2]));
    assert_eq!(diff["first_difference"]["right_seats"], json!([1]));
    let b = edit(|p| p["ticks"] = json!(95)).unwrap();
    assert_eq!(
        compare(&m, &b).unwrap()["first_difference"]["field"],
        "/ticks"
    );
    let c = edit(|p| p["budget"]["per_tick"] = json!(16)).unwrap();
    assert_eq!(
        compare(&m, &c).unwrap()["first_difference"]["phase"],
        "initial"
    );
    assert_eq!(compare(&m, &m).unwrap()["same_replay"], true);
}

#[test]
fn validated_snapshots_restore_search_motion_and_terminal_states() {
    let base = mission();
    let reference = snapshot(&base, base.ticks()).summary();
    let scratch = Scratch::new();
    let root = scratch.world();
    for stop in [0, 3, 4, 7, 8, 12, 29, 32, 34, 45, 51, 88, 173, 180] {
        let save = Store::save(&base, &root, stop, stop == 0).unwrap();
        let mut loaded = Store::open(&base, &root).unwrap();
        assert_eq!(save.state(), loaded.state());
        assert_eq!(save.digest(), loaded.digest());
        loaded.advance_to(base.ticks()).unwrap();
        assert_eq!(loaded.summary(), reference);
    }
    assert!(Store::save(&base, &root, 1, false).is_err());
    assert!(Store::save(&base, &root, 1, true).is_err());
    assert!(Store::save(&base, &root, 181, false).is_err());
}

#[test]
fn stale_or_edited_world_cannot_replace_a_committed_generation() {
    let base = mission();
    let scratch = Scratch::new();
    let root = scratch.world();
    Store::save(&base, &root, 12, true).unwrap();
    let path = root.join("crossing.json");
    let saved = fs::read(&path).unwrap();
    let other = edit(|v| v["timber"] = json!(6)).unwrap();
    assert!(Store::open(&other, &root).is_err());
    for (key, value) in [
        ("/state/supplies/timber", json!(9)),
        ("/state/pending/slices", json!(4)),
        ("/state/pending/request/stamp/geometry/0", json!(255)),
        ("/state/tick", json!(4097)),
        ("/state/creature/2", json!(20)),
        ("/digest/0", json!(0)),
    ] {
        let mut data: Value = serde_json::from_slice(&saved).unwrap();
        let old = data.pointer_mut(key).unwrap();
        *old = if *old == value { json!(1) } else { value };
        let changed = serde_json::to_vec(&data).unwrap();
        fs::write(&path, &changed).unwrap();
        assert!(Store::open(&base, &root).is_err(), "{key}");
        assert!(Store::save(&base, &root, 45, false).is_err());
        assert_eq!(fs::read(&path).unwrap(), changed);
    }
    fs::write(&path, &saved[..saved.len() - 1]).unwrap();
    assert!(Store::open(&base, &root).is_err());
    fs::write(&path, &saved).unwrap();
    assert!(Store::open(&base, &root).is_ok());
}

#[test]
fn interrupted_writes_leave_exactly_one_recoverable_commit() {
    for (phase, last) in [
        ("partial", 12),
        ("flushed", 12),
        ("verified", 12),
        ("replaced", 35),
    ] {
        let scratch = Scratch::new();
        let root = scratch.world();
        let base = mission();
        let previous = Store::save(&base, &root, 12, true).unwrap();
        assert!(previous.state().pending.is_some());
        faults::install("crossing.json", phase, None);
        assert!(Store::save(&base, &root, 35, false).is_err());
        let mut resumed = Store::open(&base, &root).unwrap();
        assert_eq!(resumed.tick(), last);
        assert_eq!(resumed.digest(), snapshot(&base, last).digest());
        resumed.advance_to(base.ticks()).unwrap();
        assert_eq!(
            resumed.summary(),
            Store::save(&base, &root, base.ticks(), false)
                .unwrap()
                .summary()
        );
    }
}

#[test]
fn real_local_submissions_match_the_entire_offline_replay() {
    let mission = mission();
    let reference = snapshot(&mission, 180).summary();
    for hosted in [false, true] {
        for first in [0, 12, 35] {
            let mut r = snapshot(&mission, first);
            let traffic = r.lab(hosted).unwrap();
            let count = 180 - first;
            assert_eq!(traffic.checked_turns, count);
            assert_eq!(traffic.local_submissions, if hosted { count } else { 0 });
            assert_eq!(traffic.guests, if hosted { 3 } else { 4 });
            assert_eq!(traffic.guest_checks, count * u32::from(traffic.guests));
            assert_eq!(r.summary(), reference);
            assert!(r.lab(hosted).is_err());
        }
    }
}
