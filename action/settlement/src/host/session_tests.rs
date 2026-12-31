use super::{tests::Scratch, *};
use crate::{Item, Mode, SAMPLE, Structure};
use sha2::{Digest, Sha256};
use std::{thread, time::Duration};
use taktvale_host::{publication::faults, session};

const NEVER: fn() -> bool = || false;

fn sample() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}

fn gather(player: u32) -> Input {
    Input::Issue(Request {
        id: Key(player, 1, 1),
        task: Task::Gather(99 + player),
    })
}

fn with<T: Send>(host: &mut Host, act: impl FnOnce(u16) -> T + Send) -> T {
    let port = host.port().unwrap();
    thread::scope(|scope| {
        let guest = scope.spawn(move || act(port));
        host.run(|| guest.is_finished()).unwrap();
        guest.join().unwrap()
    })
}

#[test]
fn race_reopening_requires_playable_stocks_and_one_possible_winner() {
    let sample = Plan::read(crate::SAMPLE.as_bytes()).unwrap();
    let mut camp = Camp::new(sample.map).unwrap();
    Race::check(&camp).unwrap();
    for pack in [
        [7, 0, 0, 0, 0],
        [0, 1, 0, 0, 1],
        [0, 0, 1, 0, 0],
        [1, 0, 0, 0, 1],
    ] {
        camp.players[0].pack = pack;
        assert!(Race::check(&camp).is_err());
    }
    camp.players[0].pack = [0, 0, 0, 2, 1];
    Race::check(&camp).unwrap();
    camp.players[1].pack = camp.players[0].pack;
    assert!(Race::check(&camp).is_err());
    camp.players[1].pack = [0; 5];
    camp.zones[0].mode = Mode::Sleep;
    assert!(Race::check(&camp).is_err());
    camp.zones[0].mode = Mode::Active;
    let cut = camp
        .nodes
        .iter_mut()
        .find(|node| node.source.item == Item::Timber)
        .unwrap();
    cut.remaining = 1;
    assert!(Race::check(&camp).is_err());
    for node in &mut camp.nodes {
        if node.source.item == Item::Timber {
            node.remaining = 0;
        }
    }
    assert!(Race::check(&camp).is_err());
}

#[test]
fn an_exhausted_builder_can_resume_after_each_single_harvest() {
    let mut camp = Camp::new(Plan::read(crate::SAMPLE.as_bytes()).unwrap().map).unwrap();
    for (i, task) in [
        Task::Gather(100),
        Task::Gather(100),
        Task::Gather(101),
        Task::Craft(Item::Board),
        Task::Craft(Item::Axe),
        Task::Gather(100),
        Task::Gather(100),
        Task::Craft(Item::Board),
        Task::Gather(100),
        Task::Gather(100),
        Task::Craft(Item::Board),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 5 {
            camp.apply(Input::Advance(60_000));
            assert_eq!(camp.players()[0].energy, 0);
            assert_eq!(camp.players()[0].pack, [0, 0, 0, 0, 1]);
        }
        let order = camp.next(1, task).unwrap();
        assert!(Race::standings(&camp, 3).allows(&camp, order));
        assert_eq!(camp.apply(Input::Issue(order)).receipts.len(), 1);
        camp.apply(Input::Ack(order.id));
        if i == 5 {
            assert_eq!(camp.players()[0].pack, [1, 0, 0, 0, 1]);
        }
        Race::check(&camp).unwrap();
    }
    assert_eq!(Race::standings(&camp, 0).winner, Some(1));
}

#[test]
fn an_order_and_its_receipt_are_one_commit() {
    for (stage, stored) in [("blocks", false), ("head", true)] {
        let disk = Scratch::new();
        let mut host = Host::listen(disk.create(0), 0, Clock::Live).unwrap();
        let port = host.port().unwrap();
        let guest = thread::spawn(move || {
            let mut guest = Guest::join(port, Role::Builder(1), &mut None, NEVER).unwrap();
            assert!(guest.request(Some(gather(1))).is_err());
            assert_eq!(guest.store().cursor(), 0);
        });
        faults::install("append", stage, None);
        assert!(host.run(NEVER).is_err());
        assert!(host.finish().is_err());
        guest.join().unwrap();

        let mut host = Host::listen(disk.open(), 0, Clock::Live).unwrap();
        assert_eq!(host.store().cursor(), if stored { 2 } else { 0 });
        let outcome = with(&mut host, |port| {
            let mut guest = Guest::join(port, Role::Builder(1), &mut None, NEVER).unwrap();
            guest.request(Some(gather(1))).unwrap().outcome
        });
        let expected = if stored {
            Outcome::Duplicate
        } else {
            Outcome::Applied
        };
        assert_eq!(outcome, expected);
        let camp = host.store().camp();
        assert_eq!(camp.players()[0].pack[0], 1);
        assert_eq!(camp.progress()[0].acknowledged, 1);
    }
}

#[test]
fn opening_a_village_confirms_what_nobody_did() {
    let disk = Scratch::new();
    let mut store = disk.create(0);
    for player in 1..=4 {
        store.step(&store.tip(), gather(player)).unwrap();
    }
    drop(store);
    let host = Host::listen(disk.open(), 0, Clock::Guided).unwrap();
    assert_eq!(host.store().cursor(), 4);
    drop(host);
    let host = Host::listen(disk.open(), 0, Clock::Live).unwrap();
    assert_eq!(host.store().cursor(), 8);
    assert!(
        host.store().camp().progress()[..4]
            .iter()
            .all(|p| p.waiting == 0)
    );
}

#[test]
fn a_racer_may_order_ten_times_a_second() {
    let mut host = Host::listen(found(&sample().map).unwrap(), 0, Clock::Race).unwrap();
    let walls = with(&mut host, |port| {
        let role = |id| Guest::join(port, Role::Builder(id), &mut None, NEVER);
        let mut one = role(1).unwrap();
        assert_eq!(one.race().unwrap().connected, 1);
        let early = one.request(Some(gather(1))).unwrap();
        assert_eq!(early.outcome, Outcome::Forbidden);
        let mut two = role(2).unwrap();
        assert!(role(3).is_err());
        let start = std::time::Instant::now();
        for n in 1..=4 {
            let order = one.camp().next(1, Task::Walk([n % 2, 0])).unwrap();
            let update = one.request(Some(Input::Issue(order))).unwrap();
            assert_ne!(update.outcome, Outcome::Forbidden);
            assert_eq!(update.race.unwrap().connected, 3);
            two.request(None).unwrap();
        }
        start.elapsed()
    });
    assert!(walls >= Duration::from_millis(300), "{walls:?}");
}

#[test]
fn a_builder_may_change_the_village_ten_times_a_second() {
    let mut host = Host::listen(found(&sample().map).unwrap(), 0, Clock::Live).unwrap();
    let spent = with(&mut host, |port| {
        let mut one = Guest::join(port, Role::Builder(1), &mut None, NEVER).unwrap();
        let mut act = |input| {
            let start = std::time::Instant::now();
            let outcome = one.request(Some(input)).unwrap().outcome;
            (outcome, start.elapsed())
        };
        for _ in 0..20 {
            assert_eq!(act(gather(2)).0, Outcome::Forbidden);
        }
        let open = Input::Set {
            chunk: 0,
            mode: Mode::Active,
        };
        [(); 4].map(|()| act(open))
    });
    assert!(
        spent
            .iter()
            .all(|(outcome, _)| *outcome == Outcome::Applied)
    );
    assert!(spent[0].1 < Duration::from_millis(90));
    assert!(
        spent[1..].iter().map(|(_, time)| *time).sum::<Duration>() >= Duration::from_millis(290)
    );
}

#[test]
fn a_builder_may_have_seen_a_slightly_older_village() {
    let mut store = found(&sample().map).unwrap();
    store
        .append(&[Event::Input(Input::Advance(1)); 100])
        .unwrap();
    let mut host = Host::listen(store, 0, Clock::Live).unwrap();
    with(&mut host, |port| {
        let mut peer = session::Guest::<Camp>::join(port, 1, &mut None, NEVER).unwrap();
        let mut send = |at, input| {
            let number = peer.submit(at, &encode_input(input).unwrap())?;
            loop {
                let answers = peer.poll()?.answers;
                if let Some(&(_, code)) = answers.iter().find(|(n, _)| *n == number) {
                    return Outcome::of(code);
                }
            }
        };
        assert_eq!(send(7, gather(1)).unwrap(), Outcome::Stale);
        assert_eq!(send(8, gather(1)).unwrap(), Outcome::Applied);
        assert_eq!(send(0, gather(1)).unwrap(), Outcome::Duplicate);
        assert!(send(1000, gather(1)).is_err());
    });
}

#[test]
fn changed_bytes_need_a_new_protocol_number() {
    let order = |task| {
        Input::Issue(Request {
            id: Key(4, 2, 0x0102_0304),
            task,
        })
    };
    let (item, count) = (Item::Stone, 3);
    let (to, from) = (10_001, 3);
    let mut bytes = vec![];
    for input in [
        order(Task::Walk([-1, 1])),
        order(Task::Gather(100)),
        order(Task::Craft(Item::Axe)),
        order(Task::Build {
            kind: Structure::Cabin,
            at: [258, 7],
        }),
        order(Task::Give { to, item, count }),
        order(Task::Take { from, item, count }),
        order(Task::Eat),
        Input::Ack(Key(1, 2, 3)),
        Input::Advance(60),
        Input::Set {
            chunk: 1,
            mode: Mode::Unloaded,
        },
        Input::Renew {
            player: 2,
            generation: 5,
        },
    ] {
        let body = encode_input(input).unwrap();
        assert_eq!(decode_input(&body).unwrap(), input);
        assert!(decode_input(&body[..15]).is_err());
        assert!(decode_input(&[&body[..], &[0]].concat()).is_err());
        bytes.extend(body);
    }
    for wrong in [0, 12, 255] {
        let mut body = encode_input(Input::Advance(60)).unwrap();
        body[0] = wrong;
        assert!(decode_input(&body).is_err());
    }
    for code in 0..7 {
        bytes.extend(format!("{:?}", Outcome::of(code).unwrap()).bytes());
    }
    for code in 0..3 {
        bytes.extend(format!("{:?}", Clock::of(code).unwrap()).bytes());
    }
    assert_eq!(
        (session::PROTOCOL, format!("{:x}", Sha256::digest(&bytes))),
        (
            1,
            String::from("f6e67c92ab60dce309b6e241cde567cc72e4405c976a2a92fb82f6c361415a3b")
        )
    );
}
