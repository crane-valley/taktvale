use super::*;
use crate::crossing::{HEARTH, Mission, SAMPLE, Take};

const WAIT: Duration = Duration::from_secs(4);
static RUN: AtomicBool = AtomicBool::new(false);

fn mission() -> Mission {
    Mission::read(HEARTH.as_bytes()).unwrap()
}

#[test]
fn lobby_requires_available_guest_seats_and_a_fresh_offline_prefix() -> io::Result<()> {
    let m = mission();
    for (host, seats) in [
        (Host::Offline, vec![3]),
        (Host::Player, vec![1]),
        (Host::Player, vec![0]),
        (Host::Dedicated, vec![5]),
        (Host::Dedicated, vec![]),
        (Host::Dedicated, vec![1, 1]),
    ] {
        assert!(Lobby::bind(0, host, &seats, Live::new(&m)?, 1).is_err());
    }
    let lobby = |l| Lobby::bind(0, Host::Player, &[2], l, 2);
    let mut l = Live::new(&m)?;
    l.guide_to(2)?;
    assert!(lobby(l).is_err());
    let mut l = Live::new(&m)?;
    l.connect(Host::Player)?;
    assert!(lobby(l).is_err());
    let mut l = Live::new(&m)?;
    l.guide_to(l.end())?;
    assert!(lobby(l).is_err());
    assert!(
        lobby(Live::new(&m)?)?
            .accept(WAIT, &AtomicBool::new(true))
            .is_err()
    );
    assert!(lobby(Live::new(&m)?)?.accept(Duration::ZERO, &RUN).is_err());
    assert!(
        lobby(Live::new(&m)?)?
            .accept(LOBBY_BUDGET + WAIT, &RUN)
            .is_err()
    );
    Ok(())
}

fn resume(l: &Live<'_>) -> io::Result<Take> {
    Take::read(&serde_json::to_vec(&l.capture()?)?)
}

#[test]
fn host_and_guests_commit_one_ordered_row_after_a_pause() -> io::Result<()> {
    for role in [Host::Player, Host::Dedicated] {
        let m = mission();
        let mut game = Live::new(&m)?;
        game.guide_to(33)?;
        let take = resume(&game)?;
        let seats = if role == Host::Player {
            vec![4, 3]
        } else {
            vec![4, 3, 2, 1]
        };
        let lobby = Lobby::bind(0, role, &seats, take.resume()?, 36)?;
        let port = lobby.port();
        let expected: Vec<_> = (33..36)
            .map(|_| {
                let mut row = game.guided().unwrap();
                row[2] = Action::Wait;
                game.step(row).unwrap();
                row
            })
            .collect();
        thread::scope(|scope| -> io::Result<()> {
            let mut peers = Vec::new();
            for &seat in &seats {
                let live = take.resume()?;
                let expected = &expected;
                peers.push(scope.spawn(move || -> io::Result<_> {
                    let mut guest = Party::join(port, seat, live, WAIT, &RUN)?;
                    for &row in expected {
                        assert_eq!(guest.step((seat == 3).then_some(Action::Wait))?, row);
                    }
                    assert!(guest.step(None).is_err());
                    guest.capture()
                }));
            }
            let mut host = lobby.accept(WAIT, &RUN)?;
            assert_eq!(host.seat(), (role == Host::Player).then_some(1));
            for row in expected.iter() {
                assert_eq!(host.step(None)?, *row);
            }
            assert_eq!(host.report()?["traffic"]["receipts"], 3 * seats.len());
            assert_eq!(host.capture()?, game.capture()?);
            for guest in peers {
                assert_eq!(guest.join().unwrap()?, game.capture()?);
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn raw(port: u16) -> io::Result<TcpStream> {
    let s = TcpStream::connect(address(port))?;
    configure_peer(&s)?;
    Ok(s)
}

fn fake_guest<'a>(live: Live<'a>) -> io::Result<(Party<'a>, TcpStream)> {
    let scope = Scope::new(&live)?;
    let end = live.end();
    let lobby = Lobby::bind(0, Host::Player, &[3], live, end)?;
    let mut s = raw(lobby.port())?;
    s.write_all(&scope.hello(3))?;
    let host = lobby.accept(WAIT, &RUN)?;
    let roster = Roster::new(Host::Player, &[3])?;
    assert_eq!(
        read_before(&mut s, Instant::now() + WAIT)?,
        scope.welcome(3, roster, end)
    );
    Ok((host, s))
}

#[test]
fn input_failure_keeps_the_previous_boundary() -> io::Result<()> {
    let m = Mission::read(SAMPLE.as_bytes())?;
    for message in [
        vec![0, 0, 0],
        submission(0, 1, 0).to_vec(),
        submission(1, 2, 0).to_vec(),
        submission(0, 2, 255).to_vec(),
        submission(0, 2, Action::Tend as u8).to_vec(),
    ] {
        let (mut host, mut guest) = fake_guest(Live::new(&m)?)?;
        let before = host.capture()?;
        guest.write_all(&message)?;
        guest.shutdown(std::net::Shutdown::Write)?;
        assert!(host.step(None).is_err());
        assert!(host.step(None).is_err());
        assert_eq!(host.capture()?, before);
    }
    Ok(())
}

#[test]
fn losing_a_receipt_preserves_the_hosts_accepted_purchase() -> io::Result<()> {
    let m = mission();
    for send_bad_ack in [false, true] {
        let mut expected = Live::new(&m)?;
        expected.guide_to(34)?;
        let (mut host, mut guest) = fake_guest(resume_for_host(&m, 34)?)?;
        let mut row = expected.guided()?;
        row[2] = Action::Tend;
        expected.step(row)?;
        guest.write_all(&submission(34, 2, Action::Tend as u8))?;
        if send_bad_ack {
            guest.write_all(&receipt(34, [0; 32]))?;
        }
        guest.shutdown(std::net::Shutdown::Write)?;
        assert!(host.step(None).is_err());
        assert!(host.step(None).is_err());
        assert_eq!(host.capture()?, expected.capture()?);
        assert_eq!(host.report()?["traffic"]["receipts"], 0);
        let checkpoint = Take::read(&serde_json::to_vec(&host.capture()?)?)?;
        let mut restarted = checkpoint.resume()?;
        restarted.guide_to(180)?;
        expected.guide_to(180)?;
        assert_eq!(restarted.capture()?, expected.capture()?);
    }
    Ok(())
}

fn resume_for_host(m: &Mission, start: u32) -> io::Result<Live<'_>> {
    let mut game = Live::new(m)?;
    game.guide_to(start)?;
    Ok(game)
}

#[test]
fn a_guest_exports_only_locally_checked_rows() -> io::Result<()> {
    let m = mission();
    for corrupt in [0, 4, 6, 7, 8, 39] {
        let live = resume_for_host(&m, 34)?;
        let before = live.capture()?;
        let scope = Scope::new(&live)?;
        let mut reference = resume_for_host(&m, 34)?;
        let mut row = reference.guided()?;
        row[2] = Action::Tend;
        let digest = reference.step(row)?.digest;
        let mut packet = update(34, row.map(|a| a as u8), digest);
        packet[corrupt] ^= 1;
        let listener = TcpListener::bind(address(0))?;
        let port = listener.local_addr()?.port();
        let result = thread::scope(|pool| -> io::Result<_> {
            let g = pool.spawn(move || -> io::Result<_> {
                let mut guest = Party::join(port, 3, live, WAIT, &RUN)?;
                assert!(guest.step(Some(Action::Tend)).is_err());
                assert!(guest.step(None).is_err());
                guest.capture()
            });
            listener.set_nonblocking(true)?;
            let mut host =
                super::super::transport::accept_before(&listener, Instant::now() + WAIT)?;
            configure_peer(&host)?;
            assert_eq!(
                read_before(&mut host, Instant::now() + WAIT)?,
                scope.hello(3)
            );
            host.write_all(&scope.welcome(3, Roster::new(Host::Player, &[3])?, 180))?;
            assert_eq!(
                read_before(&mut host, Instant::now() + WAIT)?,
                submission(34, 2, Action::Tend as u8)
            );
            host.write_all(&packet)?;
            g.join().unwrap()
        })?;
        assert_eq!(result, before);
    }
    Ok(())
}

#[test]
fn stalled_and_mismatched_hellos_do_not_claim_a_seat() -> io::Result<()> {
    let m = mission();
    let valid = resume_for_host(&m, 35)?;
    let mut other = resume_for_host(&m, 34)?;
    other.step([Action::Wait; 4])?;
    let scope = Scope::new(&valid)?;
    let different = Scope::new(&other)?;
    assert_ne!(scope.hello(2), different.hello(2));
    let lobby = Lobby::bind(0, Host::Dedicated, &[2], valid, 36)?;
    let mut stalled = raw(lobby.port())?;
    stalled.write_all(&scope.hello(2)[..5])?;
    let mut wrong = raw(lobby.port())?;
    wrong.write_all(&different.hello(2))?;
    let mut allowed = raw(lobby.port())?;
    allowed.write_all(&scope.hello(2))?;
    let host = lobby.accept(WAIT, &RUN)?;
    assert_eq!(
        read_before(&mut allowed, Instant::now() + WAIT)?,
        scope.welcome(2, Roster::new(Host::Dedicated, &[2])?, 36)
    );
    assert!(read_before::<1>(&mut wrong, Instant::now() + WAIT).is_err());
    assert_eq!(host.tick(), 35);
    Ok(())
}

#[test]
fn a_guest_can_start_before_its_host() -> io::Result<()> {
    let m = mission();
    let port = TcpListener::bind(address(0))?.local_addr()?.port();
    thread::scope(|pool| -> io::Result<()> {
        let peer = pool.spawn(|| -> io::Result<_> {
            let mut guest = Party::join(port, 2, Live::new(&m)?, WAIT, &RUN)?;
            guest.step(None)
        });
        thread::sleep(Duration::from_millis(150));
        let mut host =
            Lobby::bind(port, Host::Player, &[2], Live::new(&m)?, 1)?.accept(WAIT, &RUN)?;
        assert_eq!(host.step(None)?, peer.join().unwrap()?);
        Ok(())
    })
}

#[test]
fn a_guest_can_reclaim_a_closed_lobby_seat() -> io::Result<()> {
    let m = mission();
    let live = Live::new(&m)?;
    let scope = Scope::new(&live)?;
    let lobby = Lobby::bind(0, Host::Player, &[2, 3], live, 1)?;
    let port = lobby.port();
    let mut first = raw(port)?;
    first.write_all(&scope.hello(2))?;
    thread::scope(|pool| -> io::Result<()> {
        let host = pool.spawn(|| -> io::Result<_> { lobby.accept(WAIT, &RUN)?.step(None) });
        thread::sleep(Duration::from_millis(60));
        first.shutdown(std::net::Shutdown::Both)?;
        let guest = |seat| -> io::Result<_> {
            Party::join(port, seat, Live::new(&m)?, WAIT, &RUN)?.step(None)
        };
        let second = pool.spawn(move || guest(2));
        let third = guest(3)?;
        assert_eq!(second.join().unwrap()?, third);
        assert_eq!(host.join().unwrap()?, third);
        Ok(())
    })
}

#[test]
fn a_fast_guest_waits_through_pacing_and_another_seats_input_budget() -> io::Result<()> {
    let m = mission();
    let lobby = Lobby::bind(0, Host::Player, &[2, 3], Live::new(&m)?, 2)?;
    let port = lobby.port();
    thread::scope(|pool| -> io::Result<()> {
        let play = |seat, delay| -> io::Result<_> {
            let mut guest = Party::join(port, seat, Live::new(&m)?, WAIT, &RUN)?;
            guest.step(None)?;
            thread::sleep(delay);
            guest.step(None)
        };
        let quick = pool.spawn(move || play(2, Duration::ZERO));
        let slow = pool.spawn(move || play(3, TURN_BUDGET + Duration::from_millis(250)));
        let mut host = lobby.accept(WAIT, &RUN)?;
        host.step(None)?;
        thread::sleep(Duration::from_secs(1));
        let row = host.step(None)?;
        assert_eq!(quick.join().unwrap()?, row);
        assert_eq!(slow.join().unwrap()?, row);
        Ok(())
    })
}
