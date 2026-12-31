use super::*;

static YARD: Scope = Scope {
    wire: 2,
    phases: &[Phase::Settlement],
    radius: 24,
    bounds: 0..512,
    allows: |_, actor, owner| match actor.kind {
        Kind::Player => {
            (1..=4).contains(&actor.id)
                && actor.value <= 100
                && (actor.id == owner || actor.value == 0)
                && actor.tag == 0
        }
        Kind::Node => (100..1000).contains(&actor.id) && actor.tag < 3,
        Kind::Building => (1000..1024).contains(&actor.id) && actor.tag < 3,
        _ => false,
    },
};
static OTHER: Scope = Scope {
    wire: 1,
    phases: &[Phase::Explore],
    radius: 192,
    bounds: -512..512,
    allows: |_, _, _| true,
};

#[derive(Clone)]
struct Yard {
    players: [[i32; 2]; 4],
    nodes: Vec<(u64, [i32; 2])>,
    at: u64,
    phase: Phase,
}

impl Scene for Yard {
    fn scope(&self) -> &'static Scope {
        &YARD
    }

    fn show(&self, slot: usize, view: &mut Selection) -> io::Result<(u64, Phase)> {
        view.center(self.players[slot]);
        for (i, at) in self.players.into_iter().enumerate() {
            view.consider(Actor::player(i, at, if i == slot { 100 } else { 0 }, 0));
        }
        for &(id, at) in &self.nodes {
            view.consider(Actor {
                kind: Kind::Node,
                id,
                at,
                value: 8,
                tag: 1,
            });
        }
        Ok((self.at, self.phase))
    }
}

fn yard(at: u64) -> Yard {
    Yard {
        players: [[254, 254], [258, 254], [254, 258], [258, 258]],
        nodes: (0..24)
            .map(|i| (100 + i, [236 + 2 * i as i32, 250]))
            .collect(),
        at,
        phase: Phase::Settlement,
    }
}

fn moved(at: u64) -> Yard {
    let mut scene = yard(at);
    scene.players[0][0] += 1;
    scene
}

fn channel(id: u64, seat: u8, budget: usize) -> Channel {
    Channel::new(Subscription::new(&YARD, seat, budget).unwrap(), id).unwrap()
}

fn initial(ch: Channel) -> (Publisher, Receiver, Vec<u8>) {
    let mut tx = Publisher::new(ch);
    let mut rx = Receiver::new(ch);
    let first = tx.publish(&yard(0)).unwrap().unwrap();
    assert!(matches!(
        rx.receive(&first).unwrap(),
        Update::Applied {
            sequence: 1,
            baseline: 0,
            ..
        }
    ));
    tx.acknowledge(&rx.acknowledgement()).unwrap();
    (tx, rx, first)
}

#[test]
fn limits_and_owner_priority_survive_every_budget() {
    let source = &yard(0);
    for seat in [0, 5, 255] {
        assert!(Subscription::new(&YARD, seat, MAX_BYTES).is_err());
    }
    for budget in [0, MIN_BYTES - 1, MAX_BYTES + 1, usize::MAX] {
        assert!(Subscription::new(&YARD, 1, budget).is_err());
    }
    assert!(Channel::new(channel(2, 1, 128).subscription, 0).is_err());
    let full = channel(10, 1, MAX_BYTES)
        .subscription
        .project(source)
        .unwrap();
    let other = channel(11, 4, MAX_BYTES)
        .subscription
        .project(source)
        .unwrap();
    assert!(
        full.actors
            .iter()
            .any(|a| !other.actors.iter().any(|b| b.key() == a.key()))
    );
    for actor in full.actors.iter().filter(|a| a.kind == Kind::Player) {
        assert_eq!(actor.value, if actor.id == 1 { 100 } else { 0 });
    }
    for budget in MIN_BYTES..=MAX_BYTES {
        let ch = channel(10, 4, budget);
        let packet = Publisher::new(ch).publish(source).unwrap().unwrap();
        assert!(packet.len() <= budget);
        let mut rx = Receiver::new(ch);
        rx.receive(&packet).unwrap();
        let actors = &rx.view().unwrap().actors;
        assert!(actors.iter().any(|a| a.key() == (Kind::Player, 4)));
        assert_eq!(
            actors.len(),
            ch.subscription.capacity().min(other.actors.len())
        );
    }
}

#[test]
fn single_axis_patch_references_the_confirmed_row_and_suppresses_idle_samples() {
    let ch = channel(13, 1, MIN_BYTES);
    let (mut tx, mut rx, first) = initial(ch);
    assert_eq!(first.len(), 64);
    assert_eq!(&first[0..8], b"TVO1\x02\x01\x40\x00");
    assert!(tx.publish(&yard(1)).unwrap().is_none());
    let change = tx.publish(&moved(2)).unwrap().unwrap();
    assert_eq!(&change[wire::HEADER..], &[0, 1, 255, 0, 0, 0]);
    assert_eq!(
        rx.receive(&change).unwrap(),
        Update::Applied {
            sequence: 2,
            baseline: 1,
            changes: 1
        }
    );
    assert_eq!(rx.view().unwrap().actors[0].at, [255, 254]);
    let back = tx.publish(&yard(3)).unwrap().unwrap();
    assert_eq!(back.len(), wire::HEADER);
    assert_eq!(
        rx.receive(&back).unwrap(),
        Update::Applied {
            sequence: 3,
            baseline: 1,
            changes: 0
        }
    );
    assert_eq!(rx.view().unwrap().actors[0].at, [254, 254]);
    tx.acknowledge(&rx.acknowledgement()).unwrap();
    assert!(tx.publish(&yard(4)).unwrap().is_none());
    assert!(tx.publish(&yard(3)).is_err());
}

#[test]
fn loss_reordering_and_old_acknowledgements_cannot_roll_back_a_view() {
    let ch = channel(10, 1, MAX_BYTES);
    let (mut tx, mut rx, first) = initial(ch);
    let old = rx.acknowledgement();
    let lost = tx.publish(&moved(1)).unwrap().unwrap();
    let fresh = tx.publish(&moved(2)).unwrap().unwrap();
    assert_eq!(
        rx.receive(&fresh).unwrap(),
        Update::Applied {
            sequence: 3,
            baseline: 1,
            changes: 1
        }
    );
    let seen = rx.acknowledgement();
    for duplicate in [lost, fresh, first] {
        assert_eq!(rx.receive(&duplicate).unwrap(), Update::Stale);
        assert_eq!(rx.acknowledgement(), seen);
    }
    for ack in [seen, old, seen] {
        tx.acknowledge(&ack).unwrap();
    }
    let next = tx.publish(&yard(3)).unwrap().unwrap();
    assert_eq!(
        rx.receive(&next).unwrap(),
        Update::Applied {
            sequence: 4,
            baseline: 3,
            changes: 1
        }
    );
    tx.refresh();
    tx.acknowledge(&seen).unwrap();
    let next = tx.publish(&yard(4)).unwrap().unwrap();
    assert!(matches!(
        rx.receive(&next).unwrap(),
        Update::Applied {
            sequence: 5,
            baseline: 0,
            ..
        }
    ));
}

#[test]
fn missing_and_expired_baselines_refresh_and_reconnect_is_a_new_channel() {
    let ch = channel(7, 1, MAX_BYTES);
    let (mut tx, mut rx, original) = initial(ch);
    let old = rx.acknowledgement();
    let delta = tx.publish(&moved(1)).unwrap().unwrap();
    let mut empty = Receiver::new(ch);
    assert_eq!(empty.receive(&delta).unwrap(), Update::NeedFull);
    assert!(empty.view().is_none());
    tx.acknowledge(&empty.acknowledgement()).unwrap();
    tx.acknowledge(&old).unwrap();
    let full = tx.publish(&moved(2)).unwrap().unwrap();
    assert!(matches!(
        empty.receive(&full).unwrap(),
        Update::Applied { baseline: 0, .. }
    ));
    rx.request_full();
    assert_eq!(rx.receive(&delta).unwrap(), Update::NeedFull);
    assert_eq!(rx.view().unwrap().at, 0);
    rx.receive(&full).unwrap();
    assert_eq!(rx.view(), empty.view());
    let ack = rx.acknowledgement();
    tx.acknowledge(&ack).unwrap();
    for i in 0..=HISTORY {
        let packet = tx.publish(&yard(3 + i as u64)).unwrap().unwrap();
        let Update::Applied { baseline, .. } = rx.receive(&packet).unwrap() else {
            panic!()
        };
        assert_eq!(baseline, if i < HISTORY { 3 } else { 0 });
        assert!(tx.sent.0.len() <= HISTORY && rx.received.0.len() <= HISTORY);
        tx.acknowledge(&ack).unwrap();
    }
    let (mut new_tx, mut new_rx, _) = initial(channel(8, 1, MAX_BYTES));
    assert!(new_rx.receive(&original).is_err());
    assert!(new_tx.acknowledge(&old).is_err());
    assert_eq!(new_rx.view().unwrap().at, 0);
}

#[test]
fn malformed_frames_and_foreign_acknowledgements_do_not_publish_partial_state() {
    let ch = channel(27, 1, MAX_BYTES);
    let (mut tx, mut rx, first) = initial(ch);
    let ack = rx.acknowledgement();
    let next = tx.publish(&moved(1)).unwrap().unwrap();
    for end in 0..ack.len() {
        assert!(tx.acknowledge(&ack[..end]).is_err());
    }
    for offset in [0, 9, 12, 19] {
        let mut broken = ack;
        broken[offset] ^= 1;
        assert!(tx.acknowledge(&broken).is_err());
    }
    assert_eq!(tx.confirmed, 1);
    for end in 0..first.len() {
        let mut fresh = Receiver::new(ch);
        assert!(fresh.receive(&first[..end]).is_err());
        assert!(fresh.view().is_none());
    }
    for end in 0..next.len() {
        assert!(rx.receive(&next[..end]).is_err());
        assert_eq!(rx.acknowledgement(), ack);
    }
    for at in [
        0,
        4,
        5,
        6,
        8,
        32,
        33,
        34,
        wire::HEADER,
        wire::HEADER + 1,
        next.len() - 1,
    ] {
        let mut broken = next.clone();
        broken[at] ^= 0x80;
        assert!(rx.receive(&broken).is_err());
        assert_eq!(rx.acknowledgement(), ack);
    }
    let mut extra = next.clone();
    extra.push(0);
    assert!(rx.receive(&extra).is_err());
    assert!(rx.receive(&[0; MAX_BYTES + 1]).is_err());
    for other in [
        channel(27, 4, MAX_BYTES),
        channel(27, 1, 500),
        Channel::new(Subscription::new(&OTHER, 1, MAX_BYTES).unwrap(), 27).unwrap(),
    ] {
        assert!(Receiver::new(other).receive(&first).is_err());
    }
    rx.receive(&next).unwrap();
    assert_eq!(rx.view().unwrap().at, 1);
}

#[test]
fn distance_ties_do_not_depend_on_the_visiting_order() {
    let mut a = yard(0);
    a.players = [[128, 128], [129, 128], [127, 128], [128, 153]];
    a.nodes = vec![(100, [128, 152]), (101, [128, 104]), (102, [152, 128])];
    let mut b = a.clone();
    b.nodes.reverse();
    let small = channel(1, 1, MIN_BYTES + wire::ROW).subscription;
    let large = channel(2, 1, MAX_BYTES).subscription;
    let first = small.project(&a).unwrap();
    assert_eq!(
        first.actors.iter().map(Actor::key).collect::<Vec<_>>(),
        [(Kind::Player, 1), (Kind::Player, 2)]
    );
    let all = large.project(&a).unwrap();
    assert_eq!(all, large.project(&b).unwrap());
    assert!(all.actors.iter().any(|a| a.key() == (Kind::Node, 100)));
    assert!(!all.actors.iter().any(|a| a.key() == (Kind::Player, 4)));
}

#[test]
fn edits_use_old_indices_and_reject_duplicates_even_with_a_valid_destination_digest() {
    let ch = channel(41, 1, MAX_BYTES);
    let (_, mut rx, _) = initial(ch);
    let base = rx.received.get(1).unwrap();
    let mut next = base.view.clone();
    next.at += 1;
    next.actors.remove(1);
    next.actors[1].at[0] += 1;
    next.actors.push(Actor {
        kind: Kind::Building,
        id: 1000,
        at: [252, 254],
        value: 0,
        tag: 2,
    });
    let (packet, _) = wire::encode(ch, 2, &next, Some(base)).unwrap();
    assert_eq!(&packet[wire::HEADER..wire::HEADER + 4], &[1, 0, 2, 1]);
    let mut bad = packet.clone();
    bad[wire::HEADER + 2] = 1;
    assert!(rx.receive(&bad).is_err());
    assert_eq!(rx.view().unwrap().at, 0);
    assert_eq!(
        rx.receive(&packet).unwrap(),
        Update::Applied {
            sequence: 2,
            baseline: 1,
            changes: 3
        }
    );
    assert_eq!(rx.view(), Some(&next));
    let mut few = next.clone();
    few.at += 1;
    few.actors.truncate(1);
    few.actors[0].at = [384, 384];
    let (fallback, _) = wire::encode(ch, 3, &few, rx.received.get(2)).unwrap();
    assert_eq!(fallback.len(), MIN_BYTES);
    assert!(matches!(
        rx.receive(&fallback).unwrap(),
        Update::Applied { baseline: 0, .. }
    ));
    assert_eq!(rx.view(), Some(&few));
}

#[test]
fn valid_digest_cannot_authorize_private_fields_or_an_out_of_scope_actor() {
    let ch = channel(55, 1, MAX_BYTES);
    let (_, mut rx, _) = initial(ch);
    let good = rx.view().unwrap().clone();
    for i in 0..7 {
        let mut view = good.clone();
        match i {
            0 => view.actors[1].value = 70,
            1 => view.actors[1].at = [0, 0],
            2 => view.actors[1].kind = Kind::Boss,
            3 => view.actors[1] = view.actors[0],
            4 => view.actors[1].tag = 255,
            5 => {
                view.actors.remove(0);
            }
            _ => view.actors[0].at = [i32::MIN, i32::MAX],
        }
        let (frame, _) = wire::encode(ch, 2, &view, None).unwrap();
        assert!(rx.receive(&frame).is_err());
        assert_eq!(rx.view(), Some(&good));
    }
}

#[test]
fn a_host_cannot_publish_a_phase_that_its_readers_refuse() {
    let mut scene = yard(0);
    scene.phase = Phase::Explore;
    assert!(Publisher::new(channel(1, 1, 128)).publish(&scene).is_err());
}

#[test]
fn exhausted_channels_never_reuse_a_sequence() {
    let (mut tx, _, _) = initial(channel(1, 1, 128));
    tx.sequence = u32::MAX;
    assert!(tx.publish(&moved(1)).is_err());
    assert_eq!(tx.sequence, u32::MAX);
}

#[test]
fn only_a_complete_final_reply_can_end_a_subscription_cleanly() -> io::Result<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    let ch = channel(17, 2, MIN_BYTES);
    for reply in [&[][..], &[0], &[1, 128], &[65, 128], &[0, 128]] {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let server = thread::spawn(move || -> io::Result<()> {
            let (mut stream, _) = listener.accept()?;
            stream.set_read_timeout(Some(crate::socket::TIMEOUT))?;
            stream.read_exact(&mut [0; ACK_BYTES])?;
            let (_, _, image) = initial(ch);
            stream.write_all(&(image.len() as u16).to_le_bytes())?;
            stream.write_all(&image)?;
            stream.read_exact(&mut [0; ACK_BYTES])?;
            stream.write_all(reply)
        });
        let (mut reader, first) = Subscriber::connect(port, ch.subscription)?;
        assert!(!first.ended);
        let before = reader.view().clone();
        let result = reader.poll();
        if reply == [0, 128] {
            assert!(result?.ended);
        } else {
            assert!(result.is_err());
        }
        assert_eq!(reader.view(), &before);
        assert!(reader.poll().is_err());
        server.join().unwrap()?;
    }
    Ok(())
}

#[cfg(feature = "online")]
#[test]
fn a_private_room_cannot_open_an_unassigned_observer_listener() {
    let (_tx, rx) = std::sync::mpsc::channel();
    let mut feed = None;
    let room = crate::admission::Admission::Online(rx);
    assert!(Feed::enable(&mut feed, &room, 0, DEFAULT_GRACE).is_err());
    assert!(feed.is_none());
}

#[cfg(feature = "online")]
#[test]
fn an_authenticated_observer_cannot_change_scope_in_the_application_greeting() -> io::Result<()> {
    use crate::admission::Permit;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::{Arc, mpsc::sync_channel},
    };
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let mut client = TcpStream::connect(listener.local_addr()?)?;
    client.set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
    let (server, _) = listener.accept()?;
    let (tx, rx) = sync_channel(1);
    let channel = Arc::new(());
    tx.send((server, Permit::new(2, Arc::downgrade(&channel))))
        .unwrap();
    let mut feed = Feed::invited(rx);
    let mut hello = [0; ACK_BYTES];
    hello[..8].copy_from_slice(b"TVR1\x02\x01\x00\x02");
    client.write_all(&hello)?;
    let source = yard(0);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    client.set_nonblocking(true)?;
    loop {
        feed.poll(&source);
        match client.read(&mut [0; 1]) {
            Ok(0) => break,
            Ok(_) => panic!("Leaked a reply for a different seat"),
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => break,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::yield_now(),
            Err(e) => return Err(e),
        }
        assert!(std::time::Instant::now() < until);
    }
    Ok(())
}
