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
fn published_hearthstead_inputs_replay_through_the_live_codec() -> io::Result<()> {
    use sha2::{Digest, Sha256};

    let plan = Plan::read(include_bytes!(
        "../../../../tests/frame_schema/published/hearthstead.json"
    ))
    .map_err(invalid)?;
    assert_eq!(plan.inputs.len(), 83);
    let mut bytes = Vec::new();
    for &input in &plan.inputs {
        wire::push(&mut bytes, input)?;
    }
    let (records, remainder) = bytes.as_chunks::<24>();
    assert_eq!(INPUT_BYTES, 24);
    for (&op, record) in plan.inputs.iter().zip(records) {
        assert_eq!(encode_input(op)?.as_slice(), record);
        assert_eq!(decode_input(record)?, op);
    }
    assert!(encode_input(Input::Advance(0)).is_err());
    assert_eq!(records.len(), plan.inputs.len());
    assert!(remainder.is_empty());
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "2ba50c4d71a8accc504e1fe184a1396183c8f635f88aa7ab1ac9610ee2e216af"
    );
    let inputs = records
        .iter()
        .map(|record| wire::operation(record))
        .collect::<io::Result<Vec<_>>>()?;
    assert_eq!(inputs, plan.inputs);
    let replay = Replica::play(Plan {
        map: plan.map,
        inputs,
    })?;
    assert_eq!(replay.cursor(), 83);
    assert_eq!(replay.revision(), 124);
    assert_eq!(
        replay.tip().to_string(),
        "3067b1576f448fe05a90a4fea3dac63cf9d5e9cfe572322446735b0747f5f6b9"
    );
    assert_eq!(
        replay.camp().digest().to_string(),
        "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d"
    );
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
    assert!(endpoint("0.0.0.0:0").is_err());
    assert!(endpoint("example.invalid:7").is_err());
    Ok(())
}

#[test]
fn a_short_settlement_write_stops_at_the_last_complete_field() {
    use crate::{binary::Writer, frames::SettlementInputV1};
    let bytes = [
        5, 2, 7, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
    ];
    let order = SettlementInputV1::decode(&bytes).unwrap();
    for room in 0..=bytes.len() {
        let mut buf = [0xa5; 26];
        let mut out = Writer::new(&mut buf[1..1 + room]);
        let result = order.write(&mut out);
        if room == bytes.len() {
            result.unwrap();
        } else {
            assert_eq!(result, Err(io::ErrorKind::WriteZero));
        }
        // Four single bytes precede five little-endian words.
        let used = if room < 4 { room } else { room / 4 * 4 };
        assert_eq!(out.written(), &bytes[..used]);
        assert_eq!(buf[0], 0xa5);
        assert!(buf[1 + used..].iter().all(|&b| b == 0xa5));
    }
}

#[test]
fn settlement_layout_checks_length_then_padding_before_the_operation_tag() {
    use crate::frames::{DecodeError, SettlementInputV1 as Frame};
    for tag in 0..=255 {
        for mask in 0..32 {
            let mut bytes = [0; 24];
            bytes[0] = tag;
            for (bit, index) in [3, 20, 21, 22, 23].into_iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    bytes[index] = 1;
                }
            }
            assert_eq!(Frame::decode(&bytes[..23]), Err(DecodeError::Length));
            let decoded = Frame::decode(&bytes);
            if mask != 0 {
                assert_eq!(decoded, Err(DecodeError::Reserved));
            } else if (1..=11).contains(&tag) {
                assert_eq!(decoded.unwrap().encode().unwrap(), bytes);
            } else {
                assert_eq!(decoded, Err(DecodeError::Tag));
            }
        }
    }
}

#[test]
fn response_headers_enforce_the_same_bounds_in_both_directions() -> io::Result<()> {
    let header = Header {
        position: Position {
            revision: 0x0102_0304_0506_0708,
            tip: [0xab; 32],
        },
        clock: Clock::Race,
        players: 3,
        outcome: Outcome::Applied,
        delivery: Delivery::Current,
        bytes: 0,
    };
    let max = Kind::Transfer.limit() as usize;
    let mut bytes = vec![0xa5];
    for (delivery, tag, size) in [
        (Delivery::Current, 0, 0),
        (Delivery::Inputs, 2, 24),
        (Delivery::Inputs, 2, 24 * RECENT),
        (Delivery::Snapshot, 1, 1),
        (Delivery::Snapshot, 1, max),
    ] {
        Header {
            delivery,
            bytes: size,
            ..header
        }
        .write(&mut bytes)?;
        let mut expected = b"TVJOIN01".to_vec();
        expected.extend([1, tag, 2, 3]);
        expected.extend((size as u32).to_le_bytes());
        expected.extend([8, 7, 6, 5, 4, 3, 2, 1]);
        expected.extend([0xab; 32]);
        assert_eq!(bytes, expected);
        let read = Header::read(bytes.as_slice().try_into().unwrap())?;
        assert_eq!(
            (read.position, read.clock, read.players),
            (header.position, Clock::Race, 3)
        );
        assert_eq!(
            (read.outcome, read.delivery, read.bytes),
            (Outcome::Applied, delivery, size)
        );
    }
    let original = bytes.clone();
    for (delivery, tag, size) in [
        (Delivery::Current, 0, 1),
        (Delivery::Inputs, 2, 0),
        (Delivery::Inputs, 2, 23),
        (Delivery::Inputs, 2, 25),
        (Delivery::Inputs, 2, 24 * (RECENT + 1)),
        (Delivery::Snapshot, 1, 0),
        (Delivery::Snapshot, 1, max + 1),
        (Delivery::Snapshot, 1, usize::MAX),
    ] {
        assert!(
            Header {
                delivery,
                bytes: size,
                ..header
            }
            .write(&mut bytes)
            .is_err()
        );
        assert_eq!(bytes, original);
        let mut bad = original.clone();
        bad[9] = tag;
        bad[12..16].copy_from_slice(&(size as u32).to_le_bytes());
        assert!(Header::read(&bad.try_into().unwrap()).is_err());
    }
    for i in [0, 8, 9, 10, 11] {
        let mut bad = original.clone();
        bad[i] = u8::MAX;
        assert!(Header::read(&bad.try_into().unwrap()).is_err());
    }
    assert!(
        Header {
            clock: Clock::Live,
            ..header
        }
        .write(&mut bytes)
        .is_err()
    );
    assert_eq!(bytes, original);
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
