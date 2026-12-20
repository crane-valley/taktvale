use super::*;
use crate::session::{ATTEMPTS, Decision, Delivery, Operation, Receipt, Session};

fn input(actor: Id, target: u32, action: Action) -> Delivery {
    Delivery {
        session: 7,
        actor,
        connection: 1,
        operation: Operation::Input { target, action },
    }
}

#[test]
fn retries_and_conflicts_are_sticky_and_the_window_advances() {
    let (a, p, e) = pair(100, 100);
    let mut host = Session::new(7, a);
    assert_eq!(host.deliver(input(e, 0, Attack)), Receipt::UnknownPlayer);
    assert_eq!(
        host.deliver(input(Id(p.0, 2), 0, Left)),
        Receipt::UnknownPlayer
    );
    assert_eq!(
        host.deliver(Delivery {
            session: 8,
            ..input(p, 0, Attack)
        }),
        Receipt::StaleSession
    );
    assert_eq!(host.deliver(input(p, 13, Right)), Receipt::TooEarly);
    assert_eq!(host.deliver(input(p, 12, Left)), Receipt::Queued);
    assert_eq!(host.deliver(input(p, 12, Left)), Receipt::Duplicate);
    assert_eq!(host.deliver(input(p, 12, Right)), Receipt::Conflict);
    assert_eq!(host.deliver(input(p, 0, Dodge)), Receipt::RateLimited);
    assert_eq!(host.advance().unwrap().1[0].decision, Decision::Missing);
    assert_eq!(host.deliver(input(p, 0, Attack)), Receipt::Late);
    assert_eq!(host.deliver(input(p, 12, Right)), Receipt::Conflict);
    assert_eq!(host.deliver(input(p, 13, Right)), Receipt::Queued);
    for _ in 1..12 {
        host.advance().unwrap();
    }
    assert_eq!(host.advance().unwrap().1[0].decision, Decision::Conflict);
    assert_eq!(
        host.advance().unwrap().1[0].decision,
        Decision::Accepted(Right)
    );
    assert_eq!(host.advance().unwrap().1[0].decision, Decision::Missing);
}

#[test]
fn disconnect_discards_uncommitted_inputs_without_refreshing_the_rate_limit() {
    let (a, p, _) = pair(40, 40);
    let mut host = Session::new(7, a);
    let request = input(p, 1, Dodge);
    for _ in 0..ATTEMPTS {
        host.deliver(request);
    }
    let disconnect = Delivery {
        operation: Operation::Disconnect,
        ..request
    };
    let reconnect = Delivery {
        operation: Operation::Reconnect,
        ..request
    };
    assert_eq!(host.deliver(reconnect), Receipt::AlreadyConnected);
    assert_eq!(host.deliver(disconnect), Receipt::Disconnected);
    assert_eq!(host.deliver(request), Receipt::Offline);
    assert_eq!(host.deliver(reconnect), Receipt::Reconnected);
    assert_eq!(host.deliver(disconnect), Receipt::StaleConnection);
    assert_eq!(host.deliver(request), Receipt::StaleConnection);
    assert_eq!(
        host.deliver(Delivery {
            connection: 2,
            ..request
        }),
        Receipt::RateLimited
    );
    host.advance().unwrap();
    let (_, records) = host.advance().unwrap();
    assert_eq!(records[0].connection, 2);
    assert_eq!(records[0].decision, Decision::Missing);
}

#[test]
fn readiness_is_checked_at_commit_and_rollback_retains_the_inbox() {
    let (mut a, p, _) = pair(3, 12);
    let mut host = Session::new(7, a);
    for tick in 0..3 {
        host.deliver(input(p, tick, Attack));
    }
    for expected in [Decision::Accepted(Attack), Decision::Busy, Decision::Dead] {
        assert_eq!(host.advance().unwrap().1[0].decision, expected);
    }
    a.tick = u32::MAX - 1;
    let mut host = Session::new(7, a);
    let dodge = input(p, a.tick, Dodge);
    assert_eq!(host.deliver(dodge), Receipt::Queued);
    assert_eq!(host.advance().unwrap_err(), Error::TickLimit);
    assert_eq!(host.snapshot(), a.save());
    assert_eq!(host.deliver(dodge), Receipt::Duplicate);
}

#[test]
fn all_four_seats_have_independent_inboxes() {
    let mut a = Arena::default();
    for i in 0..4 {
        a.spawn(i, Side::Player, i, 0, 10).unwrap();
    }
    let mut host = Session::new(7, a);
    for i in (0..4).rev() {
        for t in [3, 2, 1, 0] {
            assert_eq!(host.deliver(input(Id(i, 1), t, Right)), Receipt::Queued);
        }
    }
    for tick in 1..=4 {
        let (frame, records) = host.advance().unwrap();
        assert_eq!(records.len(), 4);
        for i in 0..4 {
            assert_eq!(records[i as usize].actor, Id(i, 1));
            assert_eq!(frame.after.position(Id(i, 1)), Some((i + tick, 0)));
        }
    }
}
