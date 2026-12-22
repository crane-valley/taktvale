//! Trusted loopback for live submissions and recorded Timber Crossing inputs.
//! The host callback owns simulation. Guests verify each delivered turn.
use crate::party::{TURN_BUDGET, address, configure, invalid, read_before};
use serde::Serialize;
use std::{
    io::{self, ErrorKind, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

const SEATS: usize = 4;
const MAX_TURNS: usize = super::MAX_TICKS as usize;
const MAX_INPUT: u8 = super::Action::Tend as u8;
const JOIN_BYTES: usize = 46;
const INPUT_BYTES: usize = 6;
const UPDATE_BYTES: usize = 40;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Traffic {
    pub guests: u8,
    /// Bytes the host writes to TCP guests.
    pub sent: u64,
    /// Bytes the host reads from TCP guests, including joins.
    pub received: u64,
    pub checked_turns: u32,
    pub guest_checks: u32,
    pub local_submissions: u32,
}

#[derive(Clone, Copy)]
struct Scope {
    player_host: bool,
    start: u32,
    count: u32,
    plan: [u8; 32],
}

impl Scope {
    fn hello(self, seat: u8) -> [u8; JOIN_BYTES] {
        let mut bytes = [0; JOIN_BYTES];
        bytes[..4].copy_from_slice(b"TVC1");
        bytes[4] = seat;
        bytes[5] = u8::from(self.player_host);
        bytes[6..10].copy_from_slice(&self.start.to_le_bytes());
        bytes[10..14].copy_from_slice(&self.count.to_le_bytes());
        bytes[14..].copy_from_slice(&self.plan);
        bytes
    }

    fn seat(self, packet: [u8; JOIN_BYTES]) -> io::Result<usize> {
        let seat = usize::from(packet[4]);
        if !(usize::from(self.player_host)..SEATS).contains(&seat) {
            return Err(invalid("Invalid Timber Crossing guest seat"));
        }
        if packet != self.hello(seat as u8) {
            return Err(invalid("Timber Crossing join scope mismatch"));
        }
        Ok(seat)
    }
}

struct Peer {
    host: TcpStream,
    guest: TcpStream,
}

pub(super) fn configure_peer(socket: &TcpStream) -> io::Result<()> {
    configure(socket)?;
    socket.set_write_timeout(Some(TURN_BUDGET))
}

pub(super) fn accept_before(listener: &TcpListener, end: Instant) -> io::Result<TcpStream> {
    loop {
        match listener.accept() {
            Ok((stream, peer)) if peer.ip().is_loopback() => return Ok(stream),
            Ok(_) => return Err(invalid("Timber Crossing guest is outside loopback")),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                if Instant::now() >= end {
                    return Err(io::Error::new(
                        ErrorKind::TimedOut,
                        "Timber Crossing join timed out",
                    ));
                }
                thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(e),
        }
    }
}

fn peers(scope: Scope, order: &[usize]) -> io::Result<[Option<Peer>; SEATS]> {
    let listener = TcpListener::bind(address(0))?;
    listener.set_nonblocking(true)?;
    let bound = listener.local_addr()?;
    let mut peers = std::array::from_fn(|_| None);
    for &seat in order {
        let deadline = Instant::now() + TURN_BUDGET;
        let mut guest = TcpStream::connect_timeout(&bound, TURN_BUDGET)?;
        configure_peer(&guest)?;
        guest.write_all(&scope.hello(seat as u8))?;
        let mut host = accept_before(&listener, deadline)?;
        configure_peer(&host)?;
        let claimed = scope.seat(read_before(&mut host, deadline)?)?;
        if peers[claimed].is_some() {
            return Err(invalid("Duplicate Timber Crossing guest seat"));
        }
        if claimed != seat {
            return Err(invalid("Timber Crossing guest connection seat mismatch"));
        }
        peers[claimed] = Some(Peer { host, guest });
    }
    Ok(peers)
}

pub(super) fn submission(tick: u32, seat: usize, code: u8) -> [u8; INPUT_BYTES] {
    let [a, b, c, d] = tick.to_le_bytes();
    [a, b, c, d, seat as u8, code]
}

pub(super) fn receive(
    slots: &mut [Option<u8>; SEATS],
    tick: u32,
    seat: usize,
    packet: [u8; INPUT_BYTES],
) -> io::Result<()> {
    let [a, b, c, d, claimed, code] = packet;
    if usize::from(claimed) != seat || u32::from_le_bytes([a, b, c, d]) != tick {
        return Err(invalid("Timber Crossing input seat or tick mismatch"));
    }
    if code > MAX_INPUT {
        return Err(invalid("Undefined Timber Crossing input code"));
    }
    let slot = slots
        .get_mut(seat)
        .ok_or_else(|| invalid("Invalid Timber Crossing input seat"))?;
    if slot.is_some() {
        return Err(invalid("Duplicate Timber Crossing input"));
    }
    *slot = Some(code);
    Ok(())
}

pub(super) fn update(tick: u32, codes: [u8; SEATS], digest: [u8; 32]) -> [u8; UPDATE_BYTES] {
    let mut bytes = [0; UPDATE_BYTES];
    bytes[..4].copy_from_slice(&tick.to_le_bytes());
    bytes[4..8].copy_from_slice(&codes);
    bytes[8..].copy_from_slice(&digest);
    bytes
}

/// A trusted in-process loopback session with one TCP connection per guest.
pub struct Loopback {
    scope: Scope,
    order: Vec<usize>,
    peers: Option<[Option<Peer>; SEATS]>,
    traffic: Traffic,
}

impl Loopback {
    pub fn open(player_host: bool, start: u32, count: u32, plan: [u8; 32]) -> io::Result<Self> {
        Self::join(
            Scope {
                player_host,
                start,
                count,
                plan,
            },
            false,
        )
    }

    fn join(scope: Scope, reversed: bool) -> io::Result<Self> {
        if !(1..=MAX_TURNS as u32).contains(&scope.count) {
            return Err(invalid("Timber Crossing turn count out of bounds"));
        }
        if scope.start.checked_add(scope.count - 1).is_none() {
            return Err(invalid("Timber Crossing tick range overflow"));
        }
        let first = usize::from(scope.player_host);
        let mut order: Vec<_> = (first..SEATS).collect();
        if reversed {
            order.reverse();
        }
        let peers = peers(scope, &order)?;
        let guests = peers.iter().flatten().count() as u8;
        Ok(Self {
            scope,
            order,
            peers: Some(peers),
            traffic: Traffic {
                guests,
                received: u64::from(guests) * JOIN_BYTES as u64,
                ..Traffic::default()
            },
        })
    }

    /// Submit this tick's inputs and verify what every guest receives.
    /// An error closes the session. A callback that already committed before
    /// an I/O failure remains responsible for that authoritative turn.
    pub fn step(
        &mut self,
        tick: u32,
        expected: [u8; SEATS],
        commit: impl FnOnce(u32, [u8; SEATS]) -> io::Result<[u8; 32]>,
    ) -> io::Result<[u8; 32]> {
        self.step_checked(tick, expected, None, commit)
    }

    pub fn traffic(&self) -> Traffic {
        self.traffic
    }

    fn step_checked(
        &mut self,
        tick: u32,
        expected: [u8; SEATS],
        reference: Option<[u8; 32]>,
        commit: impl FnOnce(u32, [u8; SEATS]) -> io::Result<[u8; 32]>,
    ) -> io::Result<[u8; 32]> {
        // Keep the sockets only after a fully checked turn. Failed or
        // unwound commits can leave the authority ahead of its guests.
        let mut peers = self
            .peers
            .take()
            .ok_or_else(|| invalid("Timber Crossing loopback is closed"))?;
        if self.traffic.checked_turns == self.scope.count {
            return Err(invalid("Timber Crossing loopback has ended"));
        }
        if tick != self.scope.start + self.traffic.checked_turns {
            return Err(invalid("Unexpected Timber Crossing loopback tick"));
        }
        if expected.iter().any(|&code| code > MAX_INPUT) {
            return Err(invalid("Undefined Timber Crossing input code"));
        }

        let mut slots = [None; SEATS];
        let deadline = Instant::now() + TURN_BUDGET;
        self.order.rotate_left(1);
        for &seat in &self.order {
            let peer = peers[seat].as_mut().expect("Joined guest");
            peer.guest
                .write_all(&submission(tick, seat, expected[seat]))?;
        }
        if self.scope.player_host {
            receive(&mut slots, tick, 0, submission(tick, 0, expected[0]))?;
            self.traffic.local_submissions += 1;
        }
        for (seat, peer) in peers.iter_mut().enumerate() {
            if let Some(peer) = peer {
                receive(
                    &mut slots,
                    tick,
                    seat,
                    read_before(&mut peer.host, deadline)?,
                )?;
                self.traffic.received += INPUT_BYTES as u64;
            }
        }
        let [Some(a), Some(b), Some(c), Some(d)] = slots else {
            return Err(invalid("Missing Timber Crossing input"));
        };
        let inputs = [a, b, c, d];
        if inputs != expected {
            return Err(invalid("Timber Crossing inputs differ from the reference"));
        }
        let digest = commit(tick, inputs)?;
        let expected_digest = reference.unwrap_or(digest);
        if digest != expected_digest {
            return Err(invalid(
                "Timber Crossing host digest differs from the reference",
            ));
        }

        let packet = update(tick, inputs, digest);
        let deadline = Instant::now() + TURN_BUDGET;
        for peer in peers.iter_mut().flatten() {
            peer.host.write_all(&packet)?;
            self.traffic.sent += UPDATE_BYTES as u64;
        }
        for peer in peers.iter_mut().flatten() {
            let delivered: [u8; UPDATE_BYTES] = read_before(&mut peer.guest, deadline)?;
            if delivered[..4] != tick.to_le_bytes()
                || delivered[4..8] != expected
                || delivered[8..] != expected_digest
            {
                return Err(invalid(
                    "Timber Crossing guest update differs from the reference",
                ));
            }
            self.traffic.guest_checks += 1;
        }
        self.traffic.checked_turns += 1;
        self.peers = Some(peers);
        Ok(digest)
    }
}

/// Exercise real loopback submission and notification against an independent
/// recording. Each verified set of decoded inputs is committed once. The
/// callback's actual digest must match the reference before notification.
pub fn verify(
    player_host: bool,
    start: u32,
    plan: [u8; 32],
    turns: &[([u8; SEATS], [u8; 32])],
    commit: impl FnMut(u32, [u8; SEATS]) -> io::Result<[u8; 32]>,
) -> io::Result<Traffic> {
    verify_in_order(
        Scope {
            player_host,
            start,
            count: 0,
            plan,
        },
        turns,
        false,
        commit,
    )
}

fn verify_in_order(
    mut scope: Scope,
    turns: &[([u8; SEATS], [u8; 32])],
    reversed: bool,
    mut commit: impl FnMut(u32, [u8; SEATS]) -> io::Result<[u8; 32]>,
) -> io::Result<Traffic> {
    if !(1..=MAX_TURNS).contains(&turns.len()) {
        return Err(invalid("Timber Crossing turn count out of bounds"));
    }
    scope.count = turns.len() as u32;
    if turns
        .iter()
        .any(|(codes, _)| codes.iter().any(|&code| code > MAX_INPUT))
    {
        return Err(invalid("Undefined Timber Crossing input code"));
    }
    let mut loopback = Loopback::join(scope, reversed)?;
    for (i, &(expected, expected_digest)) in turns.iter().enumerate() {
        let tick = scope.start + i as u32;
        loopback.step_checked(tick, expected, Some(expected_digest), &mut commit)?;
    }
    Ok(loopback.traffic())
}
#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: [u8; 32] = [42; 32];
    const START: u32 = 17;
    const TURNS: [([u8; SEATS], [u8; 32]); 3] = [
        ([0, 6, 2, 3], [11; 32]),
        ([1, 2, 3, 4], [12; 32]),
        ([6, 0, 5, 1], [13; 32]),
    ];

    #[test]
    fn tcp_player_host_and_dedicated_match_in_either_arrival_order() -> io::Result<()> {
        for player_host in [true, false] {
            let expected = Traffic {
                guests: if player_host { 3 } else { 4 },
                sent: if player_host { 360 } else { 480 },
                received: if player_host { 192 } else { 256 },
                checked_turns: 3,
                guest_checks: if player_host { 9 } else { 12 },
                local_submissions: if player_host { 3 } else { 0 },
            };
            for reversed in [false, true] {
                let mut calls = Vec::new();
                let commit = |tick: u32, actual: [u8; SEATS]| {
                    calls.push((tick, actual));
                    match (tick, actual) {
                        (17, [0, 6, 2, 3]) => Ok([11; 32]),
                        (18, [1, 2, 3, 4]) => Ok([12; 32]),
                        (19, [6, 0, 5, 1]) => Ok([13; 32]),
                        _ => Err(invalid("Unexpected callback input")),
                    }
                };
                let traffic = if reversed {
                    verify_in_order(
                        Scope {
                            player_host,
                            start: START,
                            count: 0,
                            plan: PLAN,
                        },
                        &TURNS,
                        reversed,
                        commit,
                    )?
                } else {
                    verify(player_host, START, PLAN, &TURNS, commit)?
                };
                assert_eq!(traffic, expected);
                assert_eq!(
                    calls,
                    [(17, [0, 6, 2, 3]), (18, [1, 2, 3, 4]), (19, [6, 0, 5, 1])]
                );
            }
        }
        Ok(())
    }

    #[test]
    fn bad_input_does_not_replace_an_accepted_seat() -> io::Result<()> {
        let mut slots = [None; SEATS];
        assert!(receive(&mut slots, 17, 1, submission(18, 1, 6)).is_err());
        assert!(receive(&mut slots, 17, 1, submission(17, 2, 6)).is_err());
        assert!(receive(&mut slots, 17, 1, submission(17, 1, MAX_INPUT + 1)).is_err());
        assert!(receive(&mut slots, 17, 4, submission(17, 4, 6)).is_err());
        assert_eq!(slots, [None; SEATS]);
        receive(&mut slots, 17, 1, submission(17, 1, 6))?;
        assert!(receive(&mut slots, 17, 1, submission(17, 1, 0)).is_err());
        assert_eq!(slots, [None, Some(6), None, None]);
        Ok(())
    }

    #[test]
    fn join_scope_excludes_the_local_seat_and_rejects_duplicates() -> io::Result<()> {
        let scope = Scope {
            player_host: true,
            start: START,
            count: 3,
            plan: PLAN,
        };
        assert_eq!(scope.seat(scope.hello(1))?, 1);
        assert!(scope.seat(scope.hello(0)).is_err());
        assert!(scope.seat(scope.hello(4)).is_err());
        for offset in [0, 5, 6, 10, 14] {
            let mut changed = scope.hello(1);
            changed[offset] ^= 1;
            assert!(
                scope.seat(changed).is_err(),
                "Accepted changed field at byte {offset}"
            );
        }
        let dedicated = Scope {
            player_host: false,
            ..scope
        };
        assert_eq!(dedicated.seat(dedicated.hello(0))?, 0);
        assert!(dedicated.seat(scope.hello(1)).is_err());
        assert_eq!(
            peers(scope, &[1, 1]).err().unwrap().to_string(),
            "Duplicate Timber Crossing guest seat"
        );
        Ok(())
    }

    #[test]
    fn validates_bounds_before_commit_and_rejects_wrong_host_digest() {
        let unreachable = |_, _| panic!("Invalid request called commit");
        assert!(verify(true, START, PLAN, &[], unreachable).is_err());
        assert!(verify(true, u32::MAX, PLAN, &TURNS[..2], unreachable).is_err());
        assert!(
            verify(
                true,
                START,
                PLAN,
                &[([MAX_INPUT + 1; SEATS], [0; 32])],
                unreachable
            )
            .is_err()
        );
        let too_many = vec![([0; SEATS], [0; 32]); MAX_TURNS + 1];
        assert!(verify(true, START, PLAN, &too_many, unreachable).is_err());

        let mut calls = 0;
        let error = verify(true, START, PLAN, &TURNS, |_, _| {
            calls += 1;
            Ok([0; 32])
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(
            error.to_string(),
            "Timber Crossing host digest differs from the reference"
        );
    }

    #[test]
    fn stepwise_inputs_reuse_the_same_tcp_connections() -> io::Result<()> {
        for player_host in [true, false] {
            let mut link = Loopback::open(player_host, START, 2, PLAN)?;
            let ports = |link: &Loopback| -> io::Result<Vec<_>> {
                link.peers
                    .as_ref()
                    .unwrap()
                    .iter()
                    .flatten()
                    .map(|peer| peer.guest.local_addr())
                    .collect()
            };
            let joined = ports(&link)?;
            let guests = if player_host { 3 } else { 4 };
            assert_eq!(joined.len(), guests);
            for (i, (expected, digest)) in TURNS[..2].iter().copied().enumerate() {
                let tick = START + i as u32;
                let returned = link.step(tick, expected, |actual_tick, inputs| {
                    assert_eq!((actual_tick, inputs), (tick, expected));
                    Ok(digest)
                })?;
                assert_eq!(returned, digest);
                assert_eq!(ports(&link)?, joined);
                assert_eq!(link.traffic().checked_turns, i as u32 + 1);
            }
            let traffic = link.traffic();
            assert_eq!(traffic.guests, guests as u8);
            assert_eq!(traffic.received, guests as u64 * (46 + 2 * 6));
            assert_eq!(traffic.sent, guests as u64 * (2 * 40));
            assert_eq!(traffic.guest_checks, guests as u32 * 2);
            assert_eq!(traffic.local_submissions, if player_host { 2 } else { 0 });
            assert!(
                link.step(START + 2, [0; SEATS], |_, _| panic!("Completed loopback"))
                    .is_err()
            );
            assert_eq!(link.traffic(), traffic);
            assert!(link.peers.is_none());
        }
        Ok(())
    }

    #[test]
    fn duplicate_skipped_or_bad_input_ticks_close_the_session() -> io::Result<()> {
        for (rejected_tick, codes) in [
            (START, [0; SEATS]),
            (START + 2, [0; SEATS]),
            (START + 1, [MAX_INPUT + 1; SEATS]),
        ] {
            let mut link = Loopback::open(true, START, 2, PLAN)?;
            link.step(START, [0; SEATS], |_, _| Ok([1; 32]))?;
            let checked = link.traffic();
            assert!(
                link.step(rejected_tick, codes, |_, _| panic!(
                    "Invalid input committed"
                ))
                .is_err()
            );
            assert!(link.peers.is_none());
            assert!(
                link.step(START + 1, [0; SEATS], |_, _| panic!(
                    "Closed loopback reused"
                ))
                .is_err()
            );
            assert_eq!(link.traffic(), checked);
        }

        assert!(Loopback::open(false, START, 0, PLAN).is_err());
        assert!(Loopback::open(false, START, MAX_TURNS as u32 + 1, PLAN).is_err());
        assert!(Loopback::open(false, u32::MAX, 2, PLAN).is_err());
        let mut last = Loopback::open(true, u32::MAX, 1, PLAN)?;
        assert_eq!(
            last.step(u32::MAX, [0; SEATS], |_, _| Ok([2; 32]))?,
            [2; 32]
        );
        assert!(
            last.step(u32::MAX, [0; SEATS], |_, _| panic!("Completed range"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn failed_callback_reference_or_delivery_cannot_be_retried() -> io::Result<()> {
        let mut link = Loopback::open(true, START, 1, PLAN)?;
        let err = link
            .step(START, [0; SEATS], |_, _| {
                Err(io::Error::other("Commit failed"))
            })
            .unwrap_err();
        assert_eq!(err.to_string(), "Commit failed");
        assert_eq!((link.traffic().checked_turns, link.traffic().sent), (0, 0));
        assert!(link.peers.is_none());
        assert!(
            link.step(START, [0; SEATS], |_, _| panic!("Callback retried"))
                .is_err()
        );

        let mut link = Loopback::open(true, START, 1, PLAN)?;
        assert!(
            link.step_checked(START, [0; SEATS], Some([7; 32]), |_, _| Ok([2; 32]))
                .is_err()
        );
        assert_eq!((link.traffic().checked_turns, link.traffic().sent), (0, 0));
        assert!(link.peers.is_none());

        let mut link = Loopback::open(true, START, 1, PLAN)?;
        link.peers.as_ref().unwrap()[1]
            .as_ref()
            .unwrap()
            .host
            .shutdown(std::net::Shutdown::Write)?;
        let mut committed = false;
        assert!(
            link.step(START, [0; SEATS], |_, _| {
                committed = true;
                Ok([3; 32])
            })
            .is_err()
        );
        assert!(committed);
        assert_eq!(link.traffic().checked_turns, 0);
        assert!(link.peers.is_none());
        assert!(
            link.step(START, [0; SEATS], |_, _| panic!("Committed step retried"))
                .is_err()
        );
        Ok(())
    }
}
