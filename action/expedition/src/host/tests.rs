use super::*;
use crate::frontier::{Button, Mission, SAMPLE, Save};
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread::{self, JoinHandle},
    time::Instant,
};
use taktvale_host::{
    binary::Writer,
    journal::{Hash, World},
    session::{self, Refusal, Request, Session, Terms},
};
use taktvale_space::{Position, WorldAnchor, WorldTick};

const NEVER: fn() -> bool = || false;

fn mission(ticks: u32) -> Mission {
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.ticks = ticks;
    mission
}

fn short() -> Log {
    Timeline::begin(mission(128), None).unwrap()
}

fn one() -> Input {
    Input {
        x: 1,
        z: -1,
        button: Button::Use,
    }
}

fn follow(
    port: u16,
    slot: u8,
    ahead: bool,
    mut known: Option<Log>,
    until: u32,
    order: Option<Input>,
) -> JoinHandle<(Log, session::Traffic)> {
    thread::spawn(move || {
        let mut guest = Guest::join(port, slot, ahead, &mut known, NEVER).unwrap();
        while !guest.ended() && guest.log().boundary() < until {
            guest.next(|| order, NEVER).unwrap();
        }
        let traffic = guest.traffic();
        (guest.into_log().unwrap(), traffic)
    })
}

fn play(host: &mut Host, until: u32) -> Vec<Turn> {
    let mut turns = vec![];
    while host.log().boundary() < until {
        turns.push(host.turn(None, NEVER).unwrap().unwrap());
    }
    turns
}

#[test]
fn a_turn_has_one_form_for_every_control() {
    let event = |commands| {
        let mut bytes = [0; 3];
        Timeline::write(commands, &mut Writer::new(&mut bytes)).map(|()| bytes)
    };
    for code in 0..=u8::MAX {
        for slot in 0..4 {
            let packed = u32::from(code) << (6 * slot);
            let packed = packed | 0x410_4104 & !(63 << (6 * slot)) & 0xff_ffff;
            let bytes: [u8; 3] = packed.to_le_bytes()[..3].try_into().unwrap();
            match Input::unpack(code) {
                Ok(input) => {
                    let commands = Timeline::read(&bytes).unwrap();
                    assert_eq!(commands[slot], input);
                    assert_eq!(event(commands).unwrap(), bytes);
                }
                Err(_) if code == 63 => assert!(Timeline::read(&bytes).is_err()),
                Err(_) => assert!(code > 63),
            }
        }
    }
    assert!(Timeline::read(&[0; 2]).is_err());
    let wrong = Input {
        x: -2,
        ..Input::default()
    };
    assert!(event([wrong; 4]).is_err());
}

#[test]
fn a_published_expedition_keeps_its_turns_and_result() {
    let old = Save::read(include_bytes!("../../tests/published/emberford.json")).unwrap();
    let log = Recording::Local(old.clone()).restore().unwrap();
    let mut hash = Sha256::new();
    for commands in log.history() {
        let mut bytes = [0; 3];
        Timeline::write(commands, &mut Writer::new(&mut bytes)).unwrap();
        hash.update(bytes);
    }
    assert_eq!(log.position().at, 3518);
    assert_eq!(
        format!("{:x}", hash.finalize()),
        "4a7a85cbb4e04202f2e85a116c4faffbee862f44f2314640f4851b752ce77d4f"
    );
    assert_eq!(log.recording().unwrap(), Recording::Local(old));
}

#[test]
fn an_empty_seat_follows_the_script_until_its_player_returns() {
    let mut host = Host::listen(short(), 0, 2, true).unwrap();
    let port = host.port().unwrap();
    let guest = follow(port, 1, false, None, 17, Some(one()));
    assert!(host.gather(NEVER).unwrap());
    let own = Input::default();
    let first = host.turn(Some(own), NEVER).unwrap().unwrap();
    assert_eq!((first.players, first.commands[0]), (3, own));
    assert_eq!(first.commands[1], one());
    play(&mut host, 17);
    let (left, _) = guest.join().unwrap();
    assert_eq!(left.stamp(), host.log().stamp());

    while host.connected() > 0 {
        host.poll().unwrap();
    }
    for _ in 17..64 {
        let commands = host.log().game().scripted();
        let turn = host.turn(None, NEVER).unwrap().unwrap();
        assert_eq!(
            turn,
            Turn {
                commands,
                players: 1
            }
        );
    }
    let guest = follow(port, 1, false, Some(left), u32::MAX, None);
    host.gather(NEVER).unwrap();
    play(&mut host, 128);
    assert!(host.turn(None, NEVER).is_err());
    let (log, traffic) = host.finish().unwrap();
    let (copy, seen) = guest.join().unwrap();
    assert_eq!(copy.recording().unwrap(), log.recording().unwrap());
    assert_eq!(seen.catchup, 47);
    assert_eq!((traffic.session.joined, traffic.session.lost), (2, 1));
    assert_eq!(traffic.session.receipts, 1);
    assert_eq!(traffic.fallback, [0, 47, 0, 0]);
}

#[test]
fn a_guest_ahead_of_time_plays_each_input_five_turns_later() {
    let mut host = Host::listen(short(), 0, 3, true).unwrap();
    let port = host.port().unwrap();
    let guided = follow(port, 2, true, None, u32::MAX, None);
    let mut known = None;
    let joining = thread::spawn(move || {
        let mut guest = Guest::join(port, 1, true, &mut known, NEVER).unwrap();
        let mut inputs = 0;
        while !guest.ended() {
            let next = |inputs: &mut u8| {
                *inputs += 1;
                Some(Input::unpack(*inputs % 63).unwrap())
            };
            guest.next(|| next(&mut inputs), NEVER).unwrap();
        }
        inputs
    });
    host.gather(NEVER).unwrap();
    while !host.log().done() {
        let guide = host.log().game().scripted();
        let tick = host.log().boundary() as u8;
        let turn = host.turn(None, NEVER).unwrap().unwrap();
        assert_eq!(turn.commands[1], Input::unpack((tick + 1) % 63).unwrap());
        assert_eq!(turn.commands[2], guide[2]);
        assert_eq!(turn.players, 0b111);
    }
    let (log, _) = host.finish().unwrap();
    assert_eq!(joining.join().unwrap(), 128);
    assert_eq!(guided.join().unwrap().0.stamp(), log.stamp());
}

#[test]
fn a_silent_or_wrong_player_leaves_and_the_party_goes_on() {
    let mut host = Host::listen(short(), 0, 3, true).unwrap();
    let port = host.port().unwrap();
    let good = follow(port, 2, false, None, u32::MAX, Some(one()));
    let wrong: [&[(u64, &[u8])]; 6] = [
        &[],
        &[(1, &[4])],
        &[(0, &[63])],
        &[(0, &[4, 4])],
        &[(0, &[4]), (0, &[4])],
        &[(0, &[4]), (2, &[4])],
    ];
    for inputs in wrong {
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let peer = scope.spawn(|| {
                let mut peer = session::Guest::<Timeline>::join(port, 2, &mut None, NEVER).unwrap();
                let first = peer.journal().position().at;
                for &(at, body) in inputs {
                    peer.submit(first + at, body).unwrap();
                }
                while peer.poll().is_ok() && !stop.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(1));
                }
                assert!(!peer.ended());
            });
            host.gather(NEVER).unwrap();
            let start = Instant::now();
            while host.connected() & 0b10 != 0 {
                let turn = host.turn(None, NEVER).unwrap().unwrap();
                assert_eq!(turn.commands[2], one());
            }
            let slow = start.elapsed() >= Duration::from_secs(2);
            assert_eq!(slow, inputs.is_empty());
            stop.store(true, Ordering::Release);
            peer.join().unwrap();
        });
    }
    play(&mut host, 128);
    let (log, traffic) = host.finish().unwrap();
    assert_eq!(traffic.session.lost, 6);
    assert_eq!(good.join().unwrap().0.stamp(), log.stamp());
}

#[test]
fn a_guest_does_not_accept_another_input_in_its_name() {
    for (code, early) in [(4, false), (GUIDED, false), (4, true)] {
        let terms = Terms {
            seats: 0b10,
            settings: 0,
        };
        let mut host = Session::<Timeline>::listen(short(), 0, terms).unwrap();
        let port = host.port().unwrap();
        let order = (code != GUIDED).then(|| Input::unpack(code).unwrap());
        let guest = thread::spawn(move || {
            let mut guest = Guest::join(port, 1, false, &mut None, NEVER).unwrap();
            let start = Instant::now();
            let late = || start.elapsed() > Duration::from_secs(5);
            let refused = [(); 2].map(|()| guest.next(|| order, late).is_err());
            (refused, guest.log().boundary())
        });
        let mut wait = |wanted: fn(&Request) -> bool| loop {
            host.poll().unwrap();
            if let Some(taken) = host.take(|_, request| wanted(request)) {
                host.answer(&taken, 0);
                if let Request::Submit { body, .. } = taken.request {
                    assert_eq!(body, [code]);
                    host.commit(&[[one(); 4]]).unwrap();
                }
                break;
            }
        };
        wait(|request| *request == Request::Ready);
        if early {
            host.commit(&[[one(); 4]]).unwrap();
        } else {
            wait(|request| matches!(request, Request::Submit { .. }));
        }
        assert_eq!(guest.join().unwrap(), ([true; 2], 0));
    }
}

fn situated(x: i64, first: u64) -> Log {
    let placement = Placement {
        anchor: WorldAnchor::new(Position::new([x, -1, 4_096_000_000]).unwrap()),
        first_tick: WorldTick(first),
    };
    Timeline::begin(mission(128), Some(placement)).unwrap()
}

#[test]
fn a_guest_with_another_world_is_refused_even_with_the_same_turns() {
    let first = (1 << 53) - 2;
    let mut host = Host::listen(situated(-1, first), 0, 2, true).unwrap();
    let port = host.port().unwrap();
    for other in [short(), situated(0, first), situated(-1, first + 1)] {
        let refused = Guest::join(port, 1, false, &mut Some(other), || host.poll().is_err()).err();
        assert_eq!(Refusal::of(&refused.unwrap()), Some(Refusal::History));
    }
    play(&mut host, 15);
    let guest = follow(
        port,
        1,
        false,
        Some(situated(-1, first)),
        u32::MAX,
        Some(one()),
    );
    host.gather(NEVER).unwrap();
    play(&mut host, 128);
    let (log, traffic) = host.finish().unwrap();
    assert_eq!(traffic.session.catchup, 15);
    let (copy, _) = guest.join().unwrap();
    assert_eq!(copy.recording().unwrap(), log.recording().unwrap());
    let world = log.world().placed().unwrap();
    assert_eq!(world.world_tick().0, first + 128);
}

#[test]
fn a_paused_expedition_goes_on_from_its_boundary() {
    let mut host = Host::listen(short(), 0, 2, false).unwrap();
    let port = host.port().unwrap();
    let guests = [0, 1].map(|slot| follow(port, slot, false, None, u32::MAX, None));
    host.gather(NEVER).unwrap();
    let mut seen = 0;
    host.run(
        Some(30),
        NEVER,
        || None,
        |_, turn| {
            seen += u32::from(turn.players == 3);
            Ok(())
        },
    )
    .unwrap();
    let (log, traffic) = host.finish().unwrap();
    assert_eq!((log.boundary(), seen), (30, 30));
    assert_eq!(traffic.session.receipts, 2);
    let mut host = Host::listen(log, 0, 2, false).unwrap();
    let port = host.port().unwrap();
    let guests = guests.map(|guest| guest.join().unwrap().0);
    let guests: Vec<_> = guests
        .into_iter()
        .zip([0, 1])
        .map(|(log, slot)| follow(port, slot, false, Some(log), u32::MAX, None))
        .collect();
    host.gather(NEVER).unwrap();
    host.run(None, NEVER, || None, |_, _| Ok(())).unwrap();
    let (log, _) = host.finish().unwrap();
    let mut alone = short();
    alone.advance_to(128).unwrap();
    assert_eq!(log.recording().unwrap(), alone.recording().unwrap());
    let same = |hash: Hash| hash == log.stamp();
    assert!(
        guests
            .into_iter()
            .all(|g| same(g.join().unwrap().0.stamp()))
    );
}
