use super::*;
use crate::frontier::{Button, SAMPLE};
use std::thread;

fn short() -> Log {
    let mut m = Mission::read(SAMPLE.as_bytes()).unwrap();
    m.ticks = 128;
    Log::new(m).unwrap()
}
#[test]
fn compact_records_cover_all_legal_controls() {
    for value in 0..=u8::MAX {
        let Ok(c) = Input::unpack(value) else {
            assert!(value >= 63);
            continue;
        };
        let msg = submission(27, 42, c).unwrap();
        assert_eq!(admit(27, 42, msg).unwrap(), c);
        assert!(admit(28, 42, msg).is_err());
        assert!(admit(27, 43, msg).is_err());
        for i in 0..4 {
            let mut row = Turn {
                commands: Commands::default(),
                players: 1 << i,
            };
            row.commands[i] = c;
            let wire = row.encode().unwrap();
            assert_eq!(wire[3], row.players);
            assert_eq!(Turn::decode(wire).unwrap(), row);
            let bad = (u32::from_le_bytes(wire) | (63 << (6 * i))).to_le_bytes();
            assert!(Turn::decode(bad).is_err());
        }
    }
    assert!(Turn::decode([0, 0, 0, 16]).is_err());
    assert!(
        submission(
            5,
            0,
            Input {
                x: -2,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn published_emberford_inputs_replay_through_the_live_codec() -> io::Result<()> {
    let old = Save::read(include_bytes!(
        "../../../tests/frame_schema/published/emberford.json"
    ))
    .map_err(invalid)?;
    assert_eq!(old.tick, 3518);
    let mut replay = Log::new(old.mission.clone())?;
    let mut hash = Sha256::new();
    for tick in 0..old.tick {
        let mut commands = old.at(tick).map_err(invalid)?;
        for command in &mut commands {
            // Saved lanes contain controls, not connection generations.
            let body = submission(1, tick, *command)?;
            hash.update(body);
            *command = admit(1, tick, body)?;
        }
        replay.commit(Turn {
            commands,
            players: 15,
        })?;
    }
    assert_eq!(
        format!("{:x}", hash.finalize()),
        "2ef40549164700abbd0a4454b86b507e3c1c8ff344dceb76ae458859cd8a724d"
    );
    assert_eq!(replay.save(), old);
    Ok(())
}

#[test]
fn fixed_submission_bytes_preserve_control_zero_and_the_buffered_exception() {
    let binding = 0x12345678;
    let tick = 0x90abcdef;
    for code in 0..=255 {
        let bytes = [0x78, 0x56, 0x34, 0x12, 0xef, 0xcd, 0xab, 0x90, code];
        if code < 63 {
            let command = Input::unpack(code).unwrap();
            assert_eq!(submission(binding, tick, command).unwrap(), bytes);
            assert_eq!(admit(binding, tick, bytes).unwrap(), command);
            assert_eq!(
                admit_submission(binding, tick, bytes, Some(one())).unwrap(),
                command
            );
        } else {
            assert!(admit(binding, tick, bytes).is_err());
            let buffered = admit_submission(binding, tick, bytes, Some(one()));
            if code == 255 {
                assert_eq!(buffered.unwrap(), one());
            } else {
                assert!(buffered.is_err());
            }
        }
        for (b, t) in [(binding + 1, tick), (binding, tick + 1)] {
            let err = admit_submission(b, t, bytes, Some(one())).unwrap_err();
            assert_eq!(err.to_string(), "Stale expedition binding or turn");
        }
    }
    assert_eq!(Input::default().code(), Ok(4));
}

fn one() -> Input {
    Input {
        x: 1,
        z: -1,
        button: Button::Use,
    }
}
#[test]
fn missing_slot_gets_script_then_resumes_from_its_last_prefix() {
    let mut host = Host::bind(short(), 0, 2, true).unwrap();
    let port = host.port().unwrap();
    let client = thread::spawn(move || {
        let mut c = Guest::connect(short(), port, 1).unwrap();
        assert_eq!(c.binding(), 1);
        c.advance(Some(one())).unwrap();
        for _ in 1..17 {
            c.advance(None).unwrap();
        }
        c.log().save()
    });
    host.wait(TIMEOUT).unwrap();
    let first = host.advance(Some(Input::default())).unwrap();
    assert_eq!(first.players, 3);
    assert_eq!(first.commands[0], Input::default());
    assert_eq!(first.commands[1], one());
    for _ in 1..17 {
        host.advance(None).unwrap();
    }
    let checkpoint = client.join().unwrap();
    assert_eq!(checkpoint, host.log().save());
    for _ in 17..64 {
        let expected = host.log().game().scripted();
        let row = host.advance(None).unwrap();
        assert_eq!((row.commands, row.players), (expected, 1));
    }
    let resumed = thread::spawn(move || {
        let mut c = Guest::connect(Log::restore(&checkpoint).unwrap(), port, 1).unwrap();
        assert_eq!(c.binding(), 2);
        assert_eq!(c.traffic().catchup, 47);
        while !c.log().done() {
            c.advance(None).unwrap();
        }
        c.log().save()
    });
    host.wait(TIMEOUT).unwrap();
    while !host.log().done() {
        host.advance(None).unwrap();
    }
    let stats = host.traffic();
    assert_eq!(host.log().save(), resumed.join().unwrap());
    assert_eq!(
        (stats.joined, stats.lost, stats.receipts, stats.catchup),
        (2, 1, 1, 47)
    );
    assert_eq!(stats.fallback, [0, 47, 0, 0]);
    assert!(host.advance(None).is_err());
    assert!(host.poll().is_err());
}

fn reject_request(host: &mut Host, msg: [u8; HELLO]) {
    let mut s = TcpStream::connect(address(host.port().unwrap())).unwrap();
    configure(&s).unwrap();
    s.write_all(&msg).unwrap();
    let n = host.traffic().rejected;
    let start = Instant::now();
    while n == host.traffic().rejected {
        host.poll().unwrap();
        assert!(start.elapsed() < TIMEOUT);
        thread::yield_now();
    }
    assert_eq!(take::<1>(&mut s).unwrap(), [REFUSED]);
}
#[test]
fn both_greetings_preserve_the_mission_and_replay_prefix() -> io::Result<()> {
    let mut log = short();
    let row = log.commit(Turn {
        commands: Commands::default(),
        players: 3,
    })?;
    for (version, buffered) in [(b"TVF1", false), (b"TVQ1", true)] {
        let mut expected = version.to_vec();
        expected.push(2);
        expected.extend(log.id);
        expected.extend([1, 0, 0, 0]);
        expected.extend(Sha256::digest(&row[..3]));
        assert_eq!(log.hello(2, buffered)?.as_slice(), expected);
    }
    Ok(())
}

#[test]
fn stale_or_partial_greetings_do_not_displace_a_live_seat() {
    let mut host = Host::bind(short(), 0, 2, true).unwrap();
    let port = host.port().unwrap();
    let mut slow = TcpStream::connect(address(port)).unwrap();
    slow.write_all(MAGIC).unwrap();
    let hello = short().hello(1, false).unwrap();
    for i in [0, 4, 5, 36, 37, 41, 72] {
        let mut msg = hello;
        msg[i] ^= 1;
        reject_request(&mut host, msg);
    }
    let guest = thread::spawn(move || {
        let mut c = Guest::connect(short(), port, 1).unwrap();
        c.advance(Some(one())).unwrap();
        c.log().save()
    });
    host.wait(TIMEOUT).unwrap();
    reject_request(&mut host, hello);
    assert_eq!(host.advance(None).unwrap().commands[1], one());
    assert_eq!(host.log().save(), guest.join().unwrap());
    host.advance(None).unwrap();
    assert_eq!(host.connected(), 0);
    let mut changed = short();
    changed
        .commit(Turn {
            commands: Commands::default(),
            players: 3,
        })
        .unwrap();
    reject_request(&mut host, changed.hello(1, false).unwrap());
}

#[test]
fn guests_verify_their_own_command_and_the_host_state() {
    for fault in 0..6 {
        let listener = TcpListener::bind(address(0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let peer = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            configure(&s).unwrap();
            let game = short();
            assert_eq!(
                take::<HELLO>(&mut s).unwrap(),
                game.hello(2, false).unwrap()
            );
            let mut ready = [0; ACCEPT];
            ready[0] = READY;
            ready[1] = 1;
            ready[9..].copy_from_slice(&game.stamp());
            match fault {
                0 => ready[1] = 0,
                1 => ready[8] = 1,
                2 => ready[12] ^= 1,
                _ => {}
            }
            s.write_all(&ready).unwrap();
            if fault < 3 {
                return;
            }
            admit(1, 0, take(&mut s).unwrap()).unwrap();
            let mut reply = [0; 8];
            reply[4..].copy_from_slice(
                &Turn {
                    commands: [one(); 4],
                    players: 15,
                }
                .encode()
                .unwrap(),
            );
            match fault {
                3 => reply[0] = 1,
                4 => reply[7] = 3,
                _ => reply[5] ^= 16,
            }
            s.write_all(&reply).unwrap();
        });
        let joined = Guest::connect(short(), port, 2);
        if fault < 3 {
            assert!(joined.is_err());
        } else {
            let mut guest = joined.unwrap();
            assert!(guest.advance(Some(one())).is_err());
            assert_eq!(guest.log().boundary(), 0);
        }
        peer.join().unwrap();
    }
}

fn situated(x: i64, first: u64) -> Log {
    use crate::space3::{Position, WorldAnchor, WorldTick};
    let placement = Placement {
        anchor: WorldAnchor::new(Position::new([x, -1, 4_096_000_000]).unwrap()),
        first_tick: WorldTick(first),
    };
    let journal = short().save().verify().unwrap();
    Recording::capture(journal, Some(placement))
        .unwrap()
        .restore()
        .unwrap()
}

#[test]
fn hello_requires_the_same_world_even_when_every_command_is_identical() {
    let local = short();
    let local_bytes = serde_json::to_vec(&local.save()).unwrap();
    assert_eq!(
        local_bytes,
        serde_json::to_vec(&local.recording().unwrap()).unwrap()
    );
    assert_eq!(
        local.id,
        <[u8; 32]>::from(Sha256::digest(
            serde_json::to_vec(local.game().mission()).unwrap()
        ))
    );
    assert_eq!(local.stamp(), stamp(local.game()));
    let first = (1_u64 << 53) - 2;
    let placed = situated(-1, first);
    let id = placed.id;
    let mut host = Host::bind(placed, 0, 2, true).unwrap();
    for different in [local, situated(0, first), situated(-1, first + 1)] {
        assert_eq!(different.save(), host.log().save());
        assert_ne!(different.stamp(), host.log().stamp());
        reject_request(&mut host, different.hello(1, false).unwrap());
    }
    assert_eq!(host.connected(), 0);
    assert_eq!(host.traffic().rejected, 3);
    for _ in 0..15 {
        host.advance(None).unwrap();
    }
    let port = host.port().unwrap();
    let join = thread::spawn(move || {
        let mut guest = Guest::connect(situated(-1, first), port, 1).unwrap();
        assert_eq!(guest.log().boundary(), 15);
        while !guest.log().done() {
            guest.advance(Some(one())).unwrap();
        }
        guest.log().recording().unwrap()
    });
    host.wait(TIMEOUT).unwrap();
    while !host.log().done() {
        host.advance(None).unwrap();
    }
    assert_eq!(host.traffic().catchup, 15);
    assert_eq!(host.traffic().receipts, 1);
    assert_eq!(host.log().id, id);
    assert_eq!(host.log().recording().unwrap(), join.join().unwrap());
    assert_eq!(host.log().world().unwrap().world_tick().0, first + 128);
}
