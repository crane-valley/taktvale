use super::*;
use crate::hunt::{SAMPLE, Script};

fn local() -> Timeline {
    Timeline::new(Script::read(SAMPLE.as_bytes()).unwrap()).unwrap()
}
fn register(host: &mut Host, bytes: [u8; HELLO]) -> (TcpStream, bool) {
    let mut peer = TcpStream::connect(address(host.port().unwrap())).unwrap();
    configure(&peer).unwrap();
    peer.write_all(&bytes).unwrap();
    let (server, _) = host.listener.accept().unwrap();
    let accepted = host.register(server, host.invited).unwrap();
    (peer, accepted)
}
#[test]
fn only_the_invited_slot_with_the_matching_prefix_gets_a_binding() {
    let mut h = Host::bind(local(), 0, 2, false).unwrap();
    let hello = hello(&local(), 1);
    for index in [0, 4, 5, 36, 37, 40, 41, 72] {
        let mut request = hello;
        request[index] ^= 1;
        let (mut peer, ok) = register(&mut h, request);
        assert!(!ok);
        assert_eq!(take::<1>(&mut peer).unwrap(), [REJECT]);
    }
    let mut too_high = hello;
    too_high[4] = 255;
    assert!(!register(&mut h, too_high).1);
    assert_eq!(h.connected(), 0);
    let (mut peer, ok) = register(&mut h, hello);
    assert!(ok);
    assert_eq!(take::<ACCEPT>(&mut peer).unwrap()[0], OK);
    assert_eq!(h.connected(), 2);
    assert!(!register(&mut h, hello).1);
    assert_eq!(h.traffic.accepted, 1);
    peer.write_all(
        &encode_input(
            0,
            0,
            Command {
                x: 1,
                z: 0,
                button: Button::Heavy,
            },
        )
        .unwrap(),
    )
    .unwrap();
    h.advance(None).unwrap();
    assert_eq!(h.connected(), 0);
    assert_eq!(h.timeline().last().departed, [1]);
    assert_eq!(
        h.timeline().orders(0).unwrap().commands[1],
        Command::default()
    );
    let (mut peer, ok) = register(&mut h, hello);
    assert!(ok);
    let header = take::<ACCEPT>(&mut peer).unwrap();
    assert_eq!(header[1..5], 2_u32.to_le_bytes());
    assert_eq!(header[5..9], 1_u32.to_le_bytes());
    assert_eq!(
        decode_turn(take(&mut peer).unwrap()).unwrap(),
        h.timeline().orders(0).unwrap()
    );
    peer.write_all(&encode_input(1, 1, Command::default()).unwrap())
        .unwrap();
    h.advance(None).unwrap();
    assert_eq!(h.connected(), 0);
    assert!(h.timeline().last().joined.is_empty());
    assert_eq!(h.traffic.lost, 2);
}

#[test]
fn short_join_and_truncated_input_cannot_change_a_strict_turn() {
    let mut h = Host::bind(local(), 0, 1, true).unwrap();
    let mut peer = TcpStream::connect(address(h.port().unwrap())).unwrap();
    peer.write_all(PROTOCOL).unwrap();
    drop(peer);
    h.poll(1).unwrap();
    assert_eq!(h.traffic.declined, 1);
    let (mut peer, ok) = register(&mut h, hello(&local(), 0));
    assert!(ok);
    take::<ACCEPT>(&mut peer).unwrap();
    peer.write_all(&[1; 8]).unwrap();
    drop(peer);
    assert!(h.advance(None).is_err());
    assert_eq!(h.timeline().boundary(), 0);
}

#[test]
fn drop_after_commit_requires_a_disconnected_boundary_before_rebinding() {
    let mut h = Host::bind(local(), 0, 1, false).unwrap();
    h.timeline.commit(Orders::default()).unwrap();
    h.awaiting_departure = 1;
    assert_eq!(h.required(&Orders::default()), 0);
    h.advance(None).unwrap();
    assert_eq!(h.timeline.last().departed, [0]);
    assert_eq!(h.required(&Orders::default()), 1);
    let (mut peer, bound) = register(&mut h, hello(&local(), 0));
    assert!(bound);
    take::<ACCEPT>(&mut peer).unwrap();
    take::<8>(&mut peer).unwrap();
    peer.write_all(&encode_input(1, 2, Command::default()).unwrap())
        .unwrap();
    h.advance(None).unwrap();
    assert_eq!(h.timeline.last().joined, [0]);
    assert_eq!(h.timeline.hunt().state().members[0].generation, 2);
}
