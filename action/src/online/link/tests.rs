use super::*;
use crate::online::{Game, identity};

struct Keys(std::path::PathBuf);
impl Keys {
    fn new(name: &str) -> io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("taktvale-room-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_shared_source_cannot_consume_the_entire_handshake_budget() {
    let mut capacity = Handshakes::default();
    let ip = Ipv4Addr::LOCALHOST;
    let mut active: Vec<_> = (0..PER_ADDRESS)
        .map(|_| capacity.reserve(ip.into()).unwrap())
        .collect();
    assert!(capacity.reserve(ip.to_ipv6_mapped().into()).is_none());
    for i in PER_ADDRESS..NEGOTIATING {
        active.push(
            capacity
                .reserve(Ipv4Addr::new(192, 0, 2, i as u8).into())
                .unwrap(),
        );
    }
    assert!(
        capacity
            .reserve(Ipv4Addr::new(192, 0, 2, 99).into())
            .is_none()
    );
    active.clear();
    assert!(capacity.reserve(ip.into()).is_some());

    for suffix in 1..=PER_ADDRESS {
        let addr = format!("2001:db8::{}", suffix).parse().unwrap();
        active.push(capacity.reserve(addr).unwrap());
    }
    assert!(capacity.reserve("2001:db8::ff".parse().unwrap()).is_none());
    assert!(
        capacity
            .reserve("2001:db8:0:1::ff".parse().unwrap())
            .is_some()
    );
}

#[test]
fn a_member_without_a_game_cannot_keep_the_others_out() -> io::Result<()> {
    let root = Keys::new("tunnels")?;
    let dir = root.0.join("private");
    identity::provision(Game::Alder, 2, &dir, true)?;
    let host = Identity::read(&dir.join("host"))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let room = Entrance::Listen(listener).open(host)?;
    let arrive = |member: &str| -> io::Result<transport::Remote> {
        let id = Identity::read(&dir.join(member))?;
        transport::prepare(&id, &[room.endpoint], false)
    };
    for (member, limit) in [("player-1", PLAYING), ("observer-1", OBSERVING)] {
        let mut idle = (0..limit)
            .map(|_| arrive(member))
            .collect::<io::Result<Vec<_>>>()?;
        assert!(arrive(member).is_err(), "{member}");
        arrive(&member.replace('1', "2"))?;
        idle.pop();
        let start = Instant::now();
        while arrive(member).is_err() {
            assert!(start.elapsed() < Duration::from_secs(5), "{member}");
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

#[test]
fn idle_room_renewals_are_spread_and_include_time_registering_other_lanes() {
    let mut prior = Duration::ZERO;
    for lane in 1..=2 * SEATS as u8 {
        let budget = renewal_wait(lane, Duration::ZERO);
        assert!(budget >= prior + Duration::from_millis(250));
        assert!(budget <= Duration::from_secs(16));
        let age = Duration::from_secs(3);
        assert_eq!(age + renewal_wait(lane, age), budget);
        assert_eq!(renewal_wait(lane, Duration::from_secs(21)), Duration::ZERO);
        prior = budget;
    }
}

#[test]
fn a_failed_first_address_does_not_hide_a_listening_one() -> io::Result<()> {
    let player = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let valid = player.local_addr()?;
    let selected = transport::connect(&[SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), valid])?;
    assert_eq!(selected.socket.peer_addr()?, valid);
    Ok(())
}

#[test]
fn a_room_checks_certificate_routes_for_both_tls_layers() -> io::Result<()> {
    let root = Keys::new("lanes")?;
    for seats in 2..=4 {
        for readers in [false, true] {
            let dir = root.0.join(format!("{seats}-{readers}"));
            identity::provision(Game::Alder, seats, &dir, readers)?;
            let host = Identity::read(&dir.join("host"))?;
            let relay = Identity::read(&dir.join("relay"))?;
            let routes = if readers { seats * 2 } else { seats };
            assert_eq!(host.routes(), routes);
            for lane in 0..=u8::MAX {
                let hello = host.hello(lane);
                for member in 0..=usize::from(routes) + 1 {
                    let own = lane != 0 && member == 1 + usize::from(lane);
                    assert_eq!(host.admit(member, hello).is_ok(), own);
                    assert_eq!(
                        relay.admit(member, hello).is_ok(),
                        own || member == HOST && lane <= routes
                    );
                }
            }
            let mut stale = relay.hello(1);
            stale[10] ^= 1;
            assert!(host.admit(2, stale).is_err());
            assert!(relay.admit(2, stale).is_err());
            for seat in 1..=seats {
                let player = Identity::read(&dir.join(format!("player-{seat}")))?;
                assert_eq!(player.seat()?, seat);
                assert!(player.observer().is_err());
                let path = dir.join(format!("observer-{seat}"));
                assert_eq!(path.try_exists()?, readers);
                if readers {
                    let reader = Identity::read(&path)?;
                    assert_eq!(reader.observer()?, seat);
                    assert_eq!(reader.route()?, seats + seat);
                    assert!(reader.seat().is_err());
                }
            }
        }
    }
    Ok(())
}
