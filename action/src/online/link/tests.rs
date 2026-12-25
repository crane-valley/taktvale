use super::*;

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
fn a_failed_first_address_does_not_hide_a_listening_one() -> io::Result<()> {
    let player = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let valid = player.local_addr()?;
    let selected = transport::connect(&[SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), valid])?;
    assert_eq!(selected.socket.peer_addr()?, valid);
    Ok(())
}
