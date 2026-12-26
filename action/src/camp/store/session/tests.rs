use super::*;
use crate::camp::{Item, Structure};
use wire::{Header, RequestFrame};

#[test]
fn race_reopening_requires_playable_stocks_and_one_possible_winner() -> io::Result<()> {
    let sample = Plan::read(crate::camp::SAMPLE.as_bytes()).unwrap();
    let mut camp = Camp::new(sample.map).unwrap();
    Race::check(&camp)?;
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
    Race::check(&camp)?;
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
    Ok(())
}

#[test]
fn an_exhausted_builder_can_resume_after_each_single_harvest() -> io::Result<()> {
    let mut camp = Camp::new(Plan::read(crate::camp::SAMPLE.as_bytes()).unwrap().map).unwrap();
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
        Race::check(&camp)?;
    }
    assert_eq!(Race::standings(&camp, 0).winner, Some(1));
    Ok(())
}

#[test]
fn frames_use_fixed_width_canonical_operations() -> io::Result<()> {
    let key = Key(2, 3, 4);
    let req = |task| Input::Issue(Request { id: key, task });
    let position = Position {
        revision: 1000,
        tip: [240; 32],
    };
    let inputs = [
        req(Task::Walk([-8, 7])),
        req(Task::Gather(u32::MAX)),
        req(Task::Craft(Item::Board)),
        req(Task::Build {
            kind: Structure::Cabin,
            at: [257, 511],
        }),
        req(Task::Give {
            to: 1,
            item: Item::Stone,
            count: 7,
        }),
        req(Task::Take {
            from: 10002,
            item: Item::Fruit,
            count: 1,
        }),
        req(Task::Eat),
        Input::Ack(key),
        Input::Advance(600),
        Input::Set {
            chunk: 1,
            mode: Mode::Unloaded,
        },
        Input::Renew {
            player: 2,
            generation: 3,
        },
    ];
    // Published TVJOIN01 bodies. Compare the two directions independently.
    let legacy: [[u8; 24]; 11] = [
        [
            1, 248, 7, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            2, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0,
        ],
        [
            3, 4, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            4, 3, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 1, 1, 255, 1, 0, 0, 0, 0,
        ],
        [
            5, 2, 7, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            6, 3, 1, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 18, 39, 0, 0, 0, 0, 0, 0,
        ],
        [
            7, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            8, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 88, 2, 0, 0, 0, 0, 0, 0,
        ],
        [
            10, 1, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
        [
            11, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
    ];
    assert_eq!(legacy.len(), inputs.len());
    for (input, body) in inputs.into_iter().zip(legacy) {
        assert_eq!(wire::operation(&body)?, input);
        let frame = RequestFrame {
            role: Role::Builder(2),
            from: Some(position),
            input: Some(input),
        };
        let mut bytes = frame.encode()?;
        assert_eq!(bytes.len(), 80);
        assert_eq!(&bytes[56..], &body);
        let parsed = RequestFrame::decode(&bytes)?;
        assert_eq!(
            (parsed.input, parsed.role, parsed.from),
            (Some(input), frame.role, frame.from)
        );
        for i in [0, 10, 15, 79] {
            bytes[i] ^= 1;
            assert!(RequestFrame::decode(&bytes).is_err());
            bytes[i] ^= 1;
        }
    }
    for size in 0..24 {
        assert!(wire::operation(&legacy[0][..size]).is_err());
    }
    assert!(wire::operation(&[0; 25]).is_err());
    for i in [1, 2, 3, 16, 17, 18, 19, 20, 21, 22, 23] {
        let mut ack = legacy[7];
        ack[i] = 1;
        assert!(wire::operation(&ack).is_err());
    }
    for tag in (0..=255).filter(|t| !(1..=11).contains(t)) {
        let mut ack = legacy[7];
        ack[0] = tag;
        assert!(wire::operation(&ack).is_err());
    }
    let mut bad = Vec::new();
    Header {
        position,
        clock: Clock::Live,
        players: 0,
        outcome: Outcome::Synced,
        delivery: Delivery::Snapshot,
        bytes: u32::MAX as usize,
    }
    .write(&mut bad);
    assert!(Header::read(&bad.try_into().unwrap()).is_err());
    assert!(endpoint("0.0.0.0:0").is_err());
    assert!(endpoint("example.invalid:7").is_err());
    Ok(())
}

use super::super::tests::Scratch;
use host::Authority;

fn request(from: Option<Position>) -> RequestFrame {
    RequestFrame {
        role: Role::Builder(1),
        from,
        input: from.map(|_| {
            Input::Issue(Request {
                id: Key(1, 1, 1),
                task: Task::Gather(100),
            })
        }),
    }
}
fn parse(buf: &[u8]) -> io::Result<(Header, &[u8])> {
    let (header, data) = buf.split_at(wire::HEADER);
    Ok((Header::read(header.try_into().unwrap())?, data))
}

#[test]
fn a_bad_delta_cannot_publish_even_a_correct_first_operation() -> io::Result<()> {
    let d = Scratch::new();
    let mut authority = Authority::new(d.create(0), Clock::Live)?;
    let mut out = vec![];
    authority.respond(request(None), &mut out)?;
    let (h, data) = parse(&out)?;
    let original = Replica::accept(None, h, data)?.0.unwrap();
    let old = original.export()?;
    authority.respond(request(Some(h.position)), &mut out)?;
    let (h, data) = parse(&out)?;
    assert_eq!(h.delivery, Delivery::Inputs);
    assert_eq!(data.len(), 2 * wire::INPUT);
    let mut bad = h;
    bad.position.tip[0] ^= 0x80;
    assert!(Replica::accept(Some(&original), bad, data).is_err());
    let mut corrupt = data.to_vec();
    corrupt[wire::INPUT] = 255;
    assert!(Replica::accept(Some(&original), h, &corrupt).is_err());
    assert_eq!(old, original.export()?);
    let new = Replica::accept(Some(&original), h, data)?.0.unwrap();
    assert_eq!(new.revision(), 3);
    assert_eq!(new.tip(), authority.store().tip());
    Ok(())
}
#[test]
fn race_recovery_delivers_an_interrupted_receipt_exactly_once() -> io::Result<()> {
    let d = Scratch::new();
    let mut authority = Authority::new(d.create(0), Clock::Race)?;
    authority.participants(3);
    let mut out = vec![];
    authority.respond(request(None), &mut out)?;
    let order = request(Some(parse(&out)?.0.position));
    crate::publication::faults::install(super::super::HEAD, "delivered", None);
    assert!(authority.respond(order, &mut out).is_err());
    drop(authority);

    let store = d.open();
    let status = store.camp().progress()[0];
    assert_eq!(
        (status.waiting, status.highest, status.acknowledged),
        (0, 1, 0)
    );
    let before = store.view()["receivers"].clone();
    assert_eq!(before[0]["through"], 1);
    let mut recovered = Authority::new(store, Clock::Race)?;
    recovered.start()?;
    recovered.respond(order, &mut out)?;
    assert_eq!(parse(&out)?.0.outcome, Outcome::Duplicate);
    assert_eq!(recovered.store().view()["receivers"], before);
    assert_eq!(recovered.store().camp().players()[0].pack[0], 1);
    assert_eq!(recovered.store().camp().progress()[0].acknowledged, 1);
    assert_eq!(recovered.store().cursor(), 2);
    Ok(())
}

#[test]
fn recovery_records_the_pending_ack_and_keeps_the_original_receiver() -> io::Result<()> {
    let d = Scratch::new();
    let mut authority = Authority::new(d.create(0), Clock::Live)?;
    let mut out = vec![];
    authority.respond(request(None), &mut out)?;
    let order = request(Some(parse(&out)?.0.position));
    crate::publication::faults::install(super::super::HEAD, "delivered", None);
    assert!(authority.respond(order, &mut out).is_err());
    assert!(authority.respond(request(None), &mut out).is_err());
    drop(authority);
    let mut restored = Authority::new(d.open(), Clock::Live)?;
    let receivers = restored.store().view()["receivers"].clone();
    assert_eq!(receivers[0]["through"], 1);
    let mut plan = Plan {
        map: restored.store().camp().map().clone(),
        inputs: vec![Input::Advance(60)],
    };
    assert!(restored.record(plan.clone()).is_err());
    plan.inputs = vec![order.input.unwrap()];
    restored.record(plan.clone())?;
    restored.start()?;
    restored.respond(order, &mut out)?;
    assert_eq!(parse(&out)?.0.outcome, Outcome::Duplicate);
    assert_eq!(restored.store().cursor(), 2);
    assert_eq!(restored.store().view()["receivers"], receivers);
    let tape = d.path().with_file_name("recovered.json");
    restored.export_recording(&tape)?;
    assert!(restored.export_recording(&tape).is_err());
    plan.inputs.push(Input::Ack(Key(1, 1, 1)));
    assert_eq!(std::fs::read(tape)?, codec::json(&plan)?);
    let reference = Scratch::new();
    let mut oracle = reference.create(0);
    oracle.run_plan(&plan, 2)?;
    assert_eq!(oracle.tip(), restored.store().tip());
    Ok(())
}
