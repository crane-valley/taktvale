use taktvale_action::camp::*;

fn plan() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}
fn camp() -> Camp {
    Camp::new(plan().map).unwrap()
}
fn issue(c: &mut Camp, n: u32, task: Task) -> Reply {
    c.apply(Input::Issue(Request {
        id: Key(1, 1, n),
        task,
    }))
}
fn act(c: &mut Camp, task: Task) -> Receipt {
    let q = c.next(1, task).unwrap();
    let r = c.apply(Input::Issue(q));
    assert_eq!(r.status, Status::Committed);
    assert_eq!(r.receipts.len(), 1);
    assert!(c.ledger().balanced);
    r.receipts[0]
}
fn mode(c: &mut Camp, chunk: u8, mode: Mode) -> Reply {
    c.apply(Input::Set { chunk, mode })
}

#[test]
fn sample_balances_all_materials_and_visits_each_chunk() {
    let mut c = camp();
    let mut visited = vec![0];
    let mut committed = 0;
    for (i, input) in plan().inputs.into_iter().enumerate() {
        let before = c.clone();
        let r = c.apply(input);
        assert!(c.ledger().balanced);
        match i {
            1 => assert_eq!(r.status, Status::Held),
            2 => assert_eq!(r.receipts.len(), 2),
            3 | 4 => {
                assert_eq!(
                    r.status,
                    if i == 3 {
                        Status::Cached
                    } else {
                        Status::Conflict
                    }
                );
                assert_eq!(before, c);
            }
            5 => assert_eq!(r.status, Status::Deferred),
            8 => {
                assert_eq!(r.receipts.len(), 2);
                assert_eq!(r.receipts[0].request.id, Key(1, 1, 3));
                assert_eq!(r.receipts[0].tick, 125);
                assert_eq!(r.changes[0].from, Mode::Unloaded);
                assert_eq!(c.regions()[1].resumed, 125);
            }
            _ => {}
        }
        if r.status != Status::Cached {
            for v in &r.receipts {
                committed += 1;
                assert!(!matches!(v.effect, Effect::Refused(_)), "{i} {v:?}");
                if chunk(v.from) != chunk(v.to) {
                    visited.push(chunk(v.to))
                }
            }
        }
    }
    assert_eq!(visited, [0, 1, 3, 2, 0]);
    assert_eq!(committed, 29);
    assert_eq!(
        c.buildings().iter().map(|b| b.kind).collect::<Vec<_>>(),
        [Structure::Storehouse, Structure::Hearth, Structure::Cabin]
    );
    assert_eq!(c.players()[0].pack, [0, 0, 0, 0, 1]);
    assert!(
        c.progress()
            .iter()
            .all(|p| p.waiting == 0 && p.next_notification.is_none())
    );
}

#[test]
fn diagonal_waits_for_both_side_chunks_and_releases_in_issuer_order() {
    let mut c = camp();
    for id in 1..=3 {
        assert_eq!(mode(&mut c, id, Mode::Unloaded).status, Status::Updated);
    }
    assert_eq!(mode(&mut c, 0, Mode::Unloaded).status, Status::Busy);
    let step = Task::Walk([5, 4]);
    let second = Request {
        id: Key(2, 1, 1),
        task: step,
    };
    assert_eq!(c.apply(Input::Issue(second)).status, Status::Deferred);
    assert_eq!(issue(&mut c, 1, step).status, Status::Deferred);
    assert_eq!(issue(&mut c, 1, Task::Eat).status, Status::Conflict);
    assert_eq!(issue(&mut c, 2, Task::Gather(104)).status, Status::Held);
    assert_eq!(issue(&mut c, 2, Task::Eat).status, Status::Conflict);
    for id in [3, 2] {
        assert!(mode(&mut c, id, Mode::Active).receipts.is_empty());
        assert_eq!(c.players()[0].at, [254, 254]);
        assert_eq!(c.players()[0].pack, [0; 5]);
    }
    c.apply(Input::Advance(42));
    let release = mode(&mut c, 1, Mode::Active);
    assert_eq!(
        release
            .receipts
            .iter()
            .map(|r| r.request.id)
            .collect::<Vec<_>>(),
        [Key(1, 1, 1), Key(1, 1, 2), Key(2, 1, 1)]
    );
    assert!(release.receipts.iter().all(|r| r.tick == 42));
    assert_eq!(c.players()[0].at, [259, 258]);
    assert_eq!(c.players()[0].pack, [0, 0, 1, 0, 0]);
    assert!(c.ledger().balanced);
}

#[test]
fn the_last_1024_results_include_refusals_and_never_overwrite_pending_delivery() {
    let mut c = camp();
    let task = Task::Craft(Item::Board);
    for n in 1..=1024 {
        assert_eq!(
            issue(&mut c, n, task).receipts[0].effect,
            Effect::Refused(Refusal::Missing)
        );
    }
    assert_eq!(issue(&mut c, 1, task).status, Status::Cached);
    assert_eq!(issue(&mut c, 1025, task).status, Status::Backpressure);
    assert!(c.next(1, Task::Eat).is_none());
    assert_eq!(c.apply(Input::Ack(Key(1, 1, 2))).status, Status::Invalid);
    let first = c.progress()[0].next_notification.unwrap();
    let r = c.apply(Input::Ack(first.request.id));
    assert_eq!(r.receipts[0].request.id, Key(1, 1, 1025));
    assert_eq!(issue(&mut c, 1, task).status, Status::Resync);
    assert_eq!(issue(&mut c, 2, task).status, Status::Cached);
    assert_eq!(issue(&mut c, 2, Task::Eat).status, Status::Conflict);
    assert_eq!(issue(&mut c, 1025, task).status, Status::Cached);
    assert!(c.apply(Input::Ack(first.request.id)).receipts.is_empty());
    assert_eq!(c.progress()[0].next_notification.unwrap().request.id.2, 2);
    let rotate = Input::Renew {
        player: 1,
        generation: 1,
    };
    assert_eq!(c.apply(rotate).status, Status::Busy);
    for n in 2..=1025 {
        assert_eq!(
            c.apply(Input::Ack(Key(1, 1, n))).status,
            Status::Acknowledged
        )
    }
    assert_eq!(c.apply(rotate).status, Status::Updated);
    assert_eq!(issue(&mut c, 1026, task).status, Status::Resync);
    assert_eq!(c.apply(rotate).status, Status::Resync);
    assert_eq!(act(&mut c, Task::Gather(100)).request.id, Key(1, 2, 1));
}

#[test]
fn bounded_gaps_reject_conflicts_without_affecting_other_issuers() {
    let mut c = camp();
    assert_eq!(issue(&mut c, 34, Task::Eat).status, Status::Resync);
    for n in (2..=33).rev() {
        assert_eq!(issue(&mut c, n, Task::Eat).status, Status::Held)
    }
    assert_eq!(issue(&mut c, 33, Task::Eat).status, Status::Held);
    assert_eq!(
        issue(&mut c, 33, Task::Gather(100)).status,
        Status::Conflict
    );
    assert_eq!(c.pending(1).unwrap().len(), 32);
    let other = c.next(2, Task::Gather(100)).unwrap();
    assert_eq!(
        c.apply(Input::Issue(other)).receipts[0].request.id,
        Key(2, 1, 1)
    );
    assert_eq!(issue(&mut c, 1, Task::Gather(101)).receipts.len(), 33);
    assert_eq!(c.progress()[0].highest, 33);
    assert_eq!(c.progress()[1].highest, 1);
    assert_eq!(c.players()[0].energy, 99);
    assert_eq!(
        c.lookup(Key(1, 1, 33)).unwrap().effect,
        Effect::Refused(Refusal::Missing)
    );
}

#[test]
fn growth_is_settled_before_wake_and_stops_while_unloaded() {
    let mut c = camp();
    let mut spec = c.map().clone();
    spec.spawn = [[230, 220]; 4];
    spec.sources[0].at = [254, 220];
    spec.sources[0].period = 7;
    c = Camp::new(spec).unwrap();
    for _ in 0..3 {
        act(&mut c, Task::Walk([8, 0]));
    }
    for _ in 0..4 {
        act(&mut c, Task::Gather(100));
    }
    for _ in 0..3 {
        act(&mut c, Task::Walk([8, 0]));
    }
    // Move the remaining three players into the same chunk.
    for id in 2..=4 {
        for _ in 0..6 {
            let input = c.next(id, Task::Walk([8, 0])).unwrap();
            c.apply(Input::Issue(input));
        }
    }
    let mut low = c.clone();
    let mut sleeping = c.clone();
    let mut unloaded = c.clone();
    mode(&mut low, 0, Mode::Low);
    mode(&mut sleeping, 0, Mode::Sleep);
    mode(&mut unloaded, 0, Mode::Unloaded);
    assert_eq!(low.regions()[0].mode, Mode::Low);
    for _ in 0..17 {
        c.apply(Input::Advance(1));
    }
    for game in [&mut low, &mut sleeping, &mut unloaded] {
        game.apply(Input::Advance(17));
    }
    assert_eq!(low.regions()[0].processed, 12);
    assert_eq!(low.nodes()[0].remaining, 9);
    assert_eq!(sleeping.nodes()[0].remaining, 8);
    assert_eq!(unloaded.nodes()[0].remaining, 8);
    for game in [&mut low, &mut sleeping, &mut unloaded] {
        mode(game, 0, Mode::Active);
        assert_eq!(game.regions()[0].processed, 17);
        assert!(game.ledger().balanced);
    }
    assert_eq!(low, c);
    assert_eq!(sleeping, c);
    assert_eq!(c.nodes()[0].remaining, 10);
    assert_eq!(unloaded.nodes()[0].remaining, 8);
    assert_eq!(unloaded.regions()[0].resumed, 17);
    let mut promote = c.clone();
    mode(&mut promote, 0, Mode::Low);
    let r = issue(&mut promote, 11, Task::Walk([-8, 0]));
    assert_eq!(r.changes[0].to, Mode::Active);
    assert_eq!(mode(&mut promote, 0, Mode::Sleep).status, Status::Busy);
}

#[test]
fn pack_and_build_refusals_spend_nothing() {
    let mut c = camp();
    for t in [
        Task::Gather(100),
        Task::Gather(100),
        Task::Craft(Item::Board),
        Task::Gather(101),
        Task::Craft(Item::Axe),
    ] {
        act(&mut c, t);
    }
    c.apply(Input::Advance(3000));
    for _ in 0..15 {
        c.apply(Input::Advance(1200));
        assert!(matches!(
            act(&mut c, Task::Gather(100)).effect,
            Effect::Harvested { count: 2, .. }
        ));
    }
    assert_eq!(weight(c.players()[0].pack), 31);
    let ledger = c.ledger();
    let players = *c.players();
    let nodes = c.nodes().to_vec();
    for (t, reason) in [
        (Task::Gather(101), Refusal::Full),
        (Task::Gather(110), Refusal::Range),
        (
            Task::Build {
                kind: Structure::Cabin,
                at: [252, 251],
            },
            Refusal::Occupied,
        ),
        (
            Task::Build {
                kind: Structure::Cabin,
                at: [252, 252],
            },
            Refusal::Missing,
        ),
        (
            Task::Take {
                from: 2,
                item: Item::Stone,
                count: 1,
            },
            Refusal::UnknownTarget,
        ),
        (
            Task::Give {
                to: 1,
                item: Item::Timber,
                count: 1,
            },
            Refusal::Invalid,
        ),
        (
            Task::Give {
                to: 2,
                item: Item::Timber,
                count: 31,
            },
            Refusal::Missing,
        ),
    ] {
        assert_eq!(act(&mut c, t).effect, Effect::Refused(reason));
        assert_eq!(c.ledger(), ledger);
        assert_eq!(c.players(), &players);
        assert_eq!(c.nodes(), nodes);
    }
    act(
        &mut c,
        Task::Give {
            to: 2,
            item: Item::Timber,
            count: 30,
        },
    );
    assert_eq!(c.players()[1].pack[0], 30);
    assert_eq!(c.ledger(), ledger);
}

#[test]
fn map_limits_and_raw_requests_fail_without_mutation() {
    let mut p = plan();
    p.map.sources[0].id = p.map.sources[1].id;
    assert_eq!(p.map.validate(), Err("invalid_source"));
    let mut p = plan();
    p.map.recipes.axe[4] = 1;
    assert_eq!(p.map.validate(), Err("invalid_recipe"));
    let mut c = camp();
    let before = c.clone();
    for input in [
        Input::Advance(u32::MAX),
        Input::Advance(0),
        Input::Set {
            chunk: 4,
            mode: Mode::Active,
        },
        Input::Ack(Key(1, 1, 0)),
        Input::Issue(Request {
            id: Key(0, 1, 1),
            task: Task::Eat,
        }),
        Input::Issue(Request {
            id: Key(1, 1, 1),
            task: Task::Walk([i8::MIN, 0]),
        }),
        Input::Issue(Request {
            id: Key(1, 1, 1),
            task: Task::Build {
                kind: Structure::Cabin,
                at: [u16::MAX, 0],
            },
        }),
    ] {
        assert_eq!(c.apply(input).status, Status::Invalid);
        assert_eq!(c, before);
    }
    assert!(!near([65535, 65535], [0, 0]));
}

#[test]
fn deterministic_retries_never_change_the_settlement() {
    let mut c = camp();
    let mut seed = 71u64;
    for n in 0..12000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let x = (seed >> 32) as u32;
        let id = 1 + x % 4;
        let task = match x / 4 % 8 {
            0 => Task::Gather(100 + x % 6),
            1 => Task::Craft(Item::Board),
            2 => Task::Give {
                to: 1 + (id % 4),
                item: ITEMS[(x % 5) as usize],
                count: 1,
            },
            3 => Task::Build {
                kind: Structure::Hearth,
                at: c.players()[(id - 1) as usize].at,
            },
            4 => Task::Eat,
            _ => Task::Walk([(x % 17) as i8 - 8, (x / 17 % 17) as i8 - 8]),
        };
        let r = c.next(id, task).unwrap();
        let first = c.apply(Input::Issue(r));
        assert_eq!(first.status, Status::Committed);
        let prior = (*c.players(), c.ledger(), c.progress());
        let retry = c.apply(Input::Issue(r));
        assert_eq!(retry.status, Status::Cached);
        assert_eq!(retry.receipts, first.receipts);
        assert_eq!(prior, (*c.players(), c.ledger(), c.progress()));
        assert!(c.ledger().balanced);
        c.apply(Input::Ack(r.id));
        if n % 20 == 0 {
            c.apply(Input::Advance(33));
        }
    }
}
