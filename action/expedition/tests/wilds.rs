use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use taktvale_expedition::wilds::*;

fn example() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}
fn request() -> Query {
    Query {
        world: example(),
        region: [-1, 0],
        tick: 0,
        since: None,
        max_bytes: MAX_REPLY,
    }
}
fn revision(v: &Value) -> Revision {
    serde_json::from_value(v["revision"].clone()).unwrap()
}
fn actor_map(v: &Value) -> BTreeMap<u64, Value> {
    v["upsert"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (v["id"].as_u64().unwrap(), v.clone()))
        .collect()
}
#[test]
fn actual_interest_is_the_union_and_a_seat_is_never_replicated_twice() {
    let mut p = example();
    p.paths[2].start = p.paths[0].start;
    let mut w = World::new(p.clone()).unwrap();
    let mut check = |t| {
        w.advance_to(t).unwrap();
        let mut keys = BTreeSet::new();
        for slot in 0..4 {
            keys.extend(w.interest(slot).unwrap());
        }
        assert_eq!(w.active_keys().collect::<BTreeSet<_>>(), keys);
        let mut ids = BTreeSet::new();
        let mut people = 0;
        for key in keys {
            let page = w.snapshot(key).unwrap();
            assert!(page.actors.windows(2).all(|p| p[0].id < p[1].id));
            for body in page.actors {
                assert!(ids.insert(body.id));
                assert!(body.local.iter().all(|v| (0..SIDE).contains(v)));
                if body.kind == Kind::Traveller {
                    people += 1;
                    let slot = (body.id - 1) as u8;
                    assert_eq!(region(w.position(slot).unwrap()), key);
                }
            }
        }
        assert_eq!(people, 4);
        assert_eq!(w.counts().loads as usize, w.active_len() + w.sleeping_len());
        assert_eq!(
            w.counts().sleeps as usize,
            w.sleeping_len() + w.counts().wakes as usize
        );
    };
    for t in [0, 1, 2, 511, 512, 513, 1023, 1024] {
        check(t);
    }
    assert!(w.counts().wakes > 0);
    assert!(w.counts().flee_steps > 0);
    let final_hash = w.digest();
    assert_eq!(w.advance(), Err("end_of_route"));
    assert_eq!(w.digest(), final_hash);
    assert_eq!(w.advance_to(0), Err("invalid_tick"));
}
#[test]
fn signed_border_sleep_and_wake_use_the_original_individuals() {
    let mut p = example();
    p.paths.truncate(1);
    let mut w = World::new(p).unwrap();
    let before = w.snapshot([-2, 0]).unwrap();
    assert_eq!(region([-1, -SIDE - 1]), [-1, -2]);
    assert_eq!(w.position(0), Some([-512, 61440]));
    w.advance().unwrap();
    assert_eq!(w.position(0), Some([0, 61440]));
    assert_eq!(w.snapshot([-2, 0]), Err("inactive_region"));
    assert_eq!(w.snapshot([i32::MAX, 0]), Err("outside_world"));
    w.advance_to(1023).unwrap();
    assert_eq!(w.snapshot([-2, 0]), Err("inactive_region"));
    w.advance().unwrap();
    let after = w.snapshot([-2, 0]).unwrap();
    for (a, b) in before.actors.iter().zip(&after.actors) {
        assert_eq!((a.id, a.kind), (b.id, b.kind));
        for axis in 0..2 {
            assert!(a.local[axis].abs_diff(b.local[axis]) <= 544);
        }
    }
    assert_eq!(w.counts().wakes, 3);
    assert_eq!(w.counts().crossings, 2);
}
#[test]
fn path_order_does_not_affect_the_world() {
    let mut reference = World::new(example()).unwrap();
    reference.advance_to(1024).unwrap();
    assert_eq!(
        reference.schedule(),
        "777343aea35082e044b6ef9a49d5ffe469a9a32128fcdd6827f1c59a70ef0a05"
    );
    assert_eq!(
        reference.digest(),
        "63df9071f517f09c97ee97d1631eaff63e023baed3356d5a584a5d99fbad1d0f"
    );
    let p = example();
    let mut reverse = p.clone();
    reverse.paths.reverse();
    let (mut a, mut b) = (World::new(p).unwrap(), World::new(reverse).unwrap());
    for t in [0, 1, 15, 512, 1000, 1024] {
        a.advance_to(t).unwrap();
        b.advance_to(t).unwrap();
        assert_eq!(a.digest(), b.digest());
        assert_eq!(a.schedule(), b.schedule());
    }
}
#[test]
fn apply_delta_and_compare_to_fresh_view() {
    let mut q = request();
    let page = q.clone().replay().unwrap();
    let mut actors = actor_map(&page);
    let mut prev = revision(&page);
    for t in [0, 1, 4, 89, 512, 1023, 1024] {
        q.tick = t;
        q.since = None;
        let full = q.clone().replay().unwrap();
        q.since = Some(prev);
        let delta = q.clone().replay().unwrap();
        assert_eq!(delta["revision"], full["revision"]);
        assert_eq!(delta["metrics"]["pages"], 2);
        if t == 0 {
            assert_eq!(delta["upsert"], json!([]));
            assert_eq!(delta["removed"], json!([]));
        }
        if t == 1 {
            assert_eq!(delta["removed"], json!([1]));
        }
        for id in delta["removed"].as_array().unwrap() {
            actors.remove(&id.as_u64().unwrap()).unwrap();
        }
        actors.extend(actor_map(&delta));
        assert_eq!(actors, actor_map(&full));
        prev = revision(&delta);
    }
}
#[test]
fn larger_maps_copy_and_return_the_same_number_of_bytes_for_the_same_region() {
    let mut q = request();
    let mut samples = vec![];
    for r in [8, 64, 512, 4096] {
        q.world.radius = r;
        q.tick = 0;
        q.since = None;
        let first = q.clone().replay().unwrap();
        q.since = Some(revision(&first));
        q.tick = 1;
        let next = q.clone().replay().unwrap();
        for page in [&first, &next] {
            assert_eq!(
                page["metrics"]["returned_bytes"],
                serde_json::to_vec(page).unwrap().len()
            );
        }
        assert_eq!(first["metrics"]["copied_bodies"], 25);
        assert_eq!(next["metrics"]["copied_bodies"], 49);
        samples.push((
            first["metrics"].clone(),
            next["metrics"].clone(),
            actor_map(&next),
        ));
    }
    assert!(samples.windows(2).all(|v| v[0] == v[1]));
}
#[test]
fn reject_cross_region_delta_stale_ancestry_and_oversize_result() {
    let mut q = request();
    let first = q.clone().replay().unwrap();
    let bytes = first["metrics"]["returned_bytes"].as_u64().unwrap() as usize;
    q.max_bytes = bytes;
    assert_eq!(q.clone().replay().unwrap(), first);
    q.max_bytes -= 1;
    assert_eq!(q.clone().replay().unwrap_err(), "reply_limit");
    q.max_bytes = MAX_REPLY + 1;
    assert_eq!(q.clone().replay().unwrap_err(), "invalid_reply_limit");
    q.max_bytes = MAX_REPLY;
    q.since = Some(revision(&first));
    let valid = q.since.clone();
    q.since.as_mut().unwrap().digest = "A".repeat(64);
    assert_eq!(q.clone().replay().unwrap_err(), "invalid_revision");
    q.since = valid;
    q.region = [0, 0];
    assert_eq!(q.clone().replay().unwrap_err(), "revision_conflict");
    q.region = [-1, 0];
    q.world.seed += 1;
    assert_eq!(q.clone().replay().unwrap_err(), "revision_conflict");
    q.since.as_mut().unwrap().tick = 10;
    assert_eq!(q.replay().unwrap_err(), "invalid_revision");
}
#[test]
fn bounds_precede_any_motion_or_expensive_work() {
    let mut p = example();
    p.paths[0].start = [i32::MIN, i32::MAX];
    assert_eq!(p.check(), Err("outside_world"));
    p = example();
    p.paths[0].legs[0].step = [i16::MIN, 0];
    assert_eq!(p.check(), Err("invalid_leg"));
    p = example();
    p.paths[2].slot = 1;
    assert_eq!(p.check(), Err("invalid_path"));
    p = example();
    p.paths[0].legs[1].ticks -= 1;
    assert_eq!(p.check(), Err("incomplete_path"));
    p = example();
    p.radius = RADIUS;
    p.ticks = MAX_STEPS;
    for path in &mut p.paths {
        path.legs = vec![Leg {
            ticks: MAX_STEPS,
            step: [512, 512],
        }];
    }
    assert_eq!(p.check(), Ok(()));
    assert_eq!(p.budget(MAX_STEPS), Err("work_limit"));
    assert_eq!(p.budget(1), Ok(()));
    assert_eq!(Plan::read(&vec![b'x'; MAX_INPUT + 1]), Err("input_limit"));
}
#[test]
fn every_slot_can_subscribe_to_a_clipped_corner() {
    let mut p = example();
    p.radius = RADIUS;
    p.herd = 64;
    p.paths = (0..32)
        .map(|slot| Path {
            slot,
            start: [-RADIUS * SIDE, -RADIUS * SIDE],
            legs: vec![Leg {
                ticks: 1024,
                step: [0; 2],
            }],
        })
        .collect();
    let mut w = World::new(p.clone()).unwrap();
    w.advance_to(2).unwrap();
    assert_eq!(w.active_len(), 4);
    let corner = [-RADIUS, -RADIUS];
    let page = w.snapshot(corner).unwrap();
    assert_eq!(page.actors.len(), 96);
    let q = Query {
        world: p,
        region: corner,
        tick: 2,
        ..request()
    };
    assert_eq!(q.replay().unwrap()["upsert"], json!(page.actors));
}

#[test]
fn each_receiver_matches_full_views_across_crossings_and_dropped_baselines() {
    use feed::*;
    let mut w = World::new(example()).unwrap();
    let mut buffer = vec![];
    for slot in 0..4 {
        let initial = View::sample(&w, slot).unwrap();
        let mut rx = Replica::new(&w, slot).unwrap();
        assert!(initial.encode(None, &mut buffer).unwrap());
        assert!(buffer.len() <= MAX_PACKET);
        for len in 0..buffer.len() {
            assert!(rx.receive(&buffer[..len]).is_err());
        }
        assert!(rx.view().is_none());
        rx.receive(&buffer).unwrap();
        assert_eq!(rx.view(), Some(&initial));
        assert_eq!(rx.receive(&buffer), Err("stale_snapshot"));
        let mut same = Replica::new(&w, (slot + 1) % 4).unwrap();
        assert_eq!(same.receive(&buffer), Err("wrong_stream"));
    }
    let mut seats = (0..4)
        .map(|slot| {
            let v = View::sample(&w, slot).unwrap();
            let mut rx = Replica::new(&w, slot).unwrap();
            v.encode(None, &mut buffer).unwrap();
            rx.receive(&buffer).unwrap();
            (v, rx)
        })
        .collect::<Vec<_>>();
    let mut missing = 0;
    for t in (6..=1024).step_by(6) {
        w.advance_to(t).unwrap();
        for (slot, (base, rx)) in seats.iter_mut().enumerate() {
            let v = View::sample(&w, slot as u8).unwrap();
            let full = v.encode(Some(base), &mut buffer).unwrap();
            assert!(buffer.len() <= v.full_len() && buffer.len() <= MAX_PACKET);
            if t % 120 == 30 {
                *base = v;
                continue;
            }
            if t % 120 == 36 && !full {
                assert_eq!(rx.receive(&buffer), Err("need_full"));
                assert_eq!(rx.view().unwrap().tick(), t - 12);
                missing += 1;
                assert!(v.encode(None, &mut buffer).unwrap());
            }
            let mut bad = buffer.clone();
            bad[49] ^= 1;
            assert_eq!(rx.receive(&bad), Err("snapshot_corrupt"));
            assert!(rx.view().unwrap().tick() < t);
            rx.receive(&buffer).unwrap();
            assert_eq!(rx.view(), Some(&v));
            *base = v;
        }
    }
    assert!(missing > 16);
}
#[test]
fn worlds_and_seats_cannot_reuse_each_others_baselines() {
    use feed::*;
    let mut w = World::new(example()).unwrap();
    let mut p = example();
    p.seed += 1;
    let other = World::new(p).unwrap();
    let a = View::sample(&w, 1).unwrap();
    let b = View::sample(&other, 1).unwrap();
    let c = View::sample(&w, 0).unwrap();
    let mut rx = Replica::new(&w, 1).unwrap();
    let mut packet = vec![];
    b.encode(None, &mut packet).unwrap();
    assert_eq!(rx.receive(&packet), Err("wrong_stream"));
    assert!(View::sample(&w, 4).is_err());
    assert_eq!(rx.receive(&vec![0; MAX_PACKET + 1]), Err("packet_limit"));
    w.advance().unwrap();
    let next = View::sample(&w, 1).unwrap();
    for bad in [&b, &c, &next] {
        assert_eq!(next.encode(Some(bad), &mut packet), Err("invalid_baseline"));
    }
    assert!(!next.encode(Some(&a), &mut packet).unwrap());
    assert_eq!(rx.receive(&packet), Err("need_full"));
    a.encode(None, &mut packet).unwrap();
    rx.receive(&packet).unwrap();
    next.encode(Some(&a), &mut packet).unwrap();
    for n in [0, 8, 72, packet.len() - 1] {
        assert!(rx.receive(&packet[..n]).is_err());
        assert_eq!(rx.view(), Some(&a));
    }
    rx.receive(&packet).unwrap();
    assert_eq!(rx.view(), Some(&next));
}

#[test]
fn the_largest_view_has_a_fixed_byte_ceiling_and_checks_the_receivers_limits() {
    use feed::*;
    let mut p = example();
    p.herd = MAX_HERD as u8;
    p.paths = (0..32)
        .map(|slot| Path {
            slot,
            start: [0, 0],
            legs: vec![Leg {
                ticks: 1024,
                step: [0; 2],
            }],
        })
        .collect();
    let w = World::new(p).unwrap();
    let mut rx = Replica::new(&w, 31).unwrap();
    let v = View::sample(&w, 31).unwrap();
    let mut bytes = vec![];
    assert!(v.encode(None, &mut bytes).unwrap());
    assert_eq!(bytes.len(), MAX_PACKET);
    assert_eq!(v.actors().len(), MAX_ROWS);
    let mut late = bytes.clone();
    late[37..41].copy_from_slice(&1025_u32.to_le_bytes());
    assert_eq!(rx.receive(&late), Err("stale_snapshot"));
    let mut smaller = bytes.clone();
    smaller.truncate(smaller.len() - 17);
    smaller[45..47].copy_from_slice(&((MAX_ROWS - 1) as u16).to_le_bytes());
    assert_eq!(rx.receive(&smaller), Err("invalid_population"));
    assert!(rx.view().is_none());
    rx.receive(&bytes).unwrap();
    assert_eq!(rx.view(), Some(&v));
}
