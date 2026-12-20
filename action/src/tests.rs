mod combat;
mod ordering;
mod save;
mod session;

use super::*;
use Action::*;

fn cmd(actor: Id, action: Action) -> Command {
    Command { actor, action }
}

fn pair(player: u8, enemy: u8) -> (Arena, Id, Id) {
    let mut a = Arena::default();
    let p = a.spawn(0, Side::Player, 0, 0, player).unwrap();
    let e = a.spawn(1, Side::Enemy, 1, 1, enemy).unwrap();
    (a, p, e)
}

#[test]
fn stationary_duels_match_the_two_strike_schedule() {
    for p_hp in 1..=7 {
        for e_hp in 1..=7 {
            let (mut a, p, e) = pair(p_hp, e_hp);
            let mut remaining = [p_hp, e_hp];
            for t in 0..4 {
                let commands = [cmd(p, Attack)];
                let frame = a.step(if t == 0 { &commands } else { &[] }).unwrap();
                let mut expected = Vec::new();
                if matches!(t, 1 | 3) && !remaining.contains(&0) {
                    for (target, attacker) in [(p, e), (e, p)] {
                        expected.push(Event::Hit(Hit {
                            target,
                            attacker,
                            start: 0,
                            window: if t == 1 { 0 } else { 1 },
                        }));
                    }
                    for (id, hp) in [p, e].into_iter().zip(&mut remaining) {
                        *hp = hp.saturating_sub(3);
                        if *hp == 0 {
                            expected.push(Event::Death(id));
                        }
                    }
                }
                assert_eq!(frame.events, expected);
                assert_eq!([a.hp(p).unwrap_or(0), a.hp(e).unwrap_or(0)], remaining);
                assert_eq!(frame.before.tick, t);
                assert_eq!(frame.after, a);
            }
        }
    }
}

#[test]
fn dodge_ends_before_the_last_contact_in_the_first_window() {
    let (mut a, p, _) = pair(10, 10);
    a.step(&[cmd(p, Dodge)]).unwrap();
    assert_eq!(a.step(&[cmd(p, Right)]), Err(Error::Busy));
    assert!(a.step(&[]).unwrap().events.is_empty());
    a.step(&[cmd(p, Attack)]).unwrap();
    assert_eq!(a.hp(p), Some(7));
    a.step(&[]).unwrap();
    assert_eq!(a.hp(p), Some(4));
}

#[test]
fn input_order_and_bot_ties_use_the_start_snapshot() {
    let mut a = Arena::default();
    let e = a.spawn(2, Side::Enemy, 8, 1, 10).unwrap();
    let p = a.spawn(0, Side::Player, 6, 1, 10).unwrap();
    let q = a.spawn(1, Side::Player, 10, 1, 10).unwrap();
    let mut b = a;
    let frame = a.step(&[cmd(p, Left), cmd(q, Left)]).unwrap();
    assert_eq!(frame, b.step(&[cmd(q, Left), cmd(p, Left)]).unwrap());
    assert_eq!(frame.commands.last(), Some(&cmd(e, Left)));
    assert_eq!(a.get(e).unwrap().x, 7);
}

#[test]
fn contact_uses_post_move_coordinates_and_clamps_at_edges() {
    let (mut a, p, _) = pair(9, 9);
    a.step(&[cmd(p, Up)]).unwrap();
    assert_eq!(a.get(p).unwrap().y, 0);
    let q = a.spawn(2, Side::Player, 2, 2, 9).unwrap();
    let r = a.spawn(3, Side::Player, EDGE, EDGE, 9).unwrap();
    a.step(&[cmd(q, Right), cmd(r, Down)]).unwrap();
    assert_eq!(a.get(r).unwrap().y, EDGE);
    assert_eq!(a.hp(q), Some(9));
    a.step(&[cmd(q, Left)]).unwrap();
    assert_eq!(a.hp(q), Some(6));
}

#[test]
fn a_new_generation_can_take_a_hit_in_the_same_window() {
    let (mut a, p, _) = pair(3, 9);
    a.step(&[]).unwrap();
    a.step(&[]).unwrap();
    let q = a.spawn(0, Side::Player, 0, 0, 9).unwrap();
    assert_eq!(q, Id(0, 2));
    assert_eq!(a.step(&[cmd(p, Dodge)]), Err(Error::StaleId));
    a.step(&[]).unwrap();
    assert_eq!(a.hp(q), Some(6));
    assert_eq!(a.hp(p), None);
}

#[test]
fn exhausted_slots_never_wrap() {
    let (mut a, _, _) = pair(3, 9);
    a.slots[0].generation = u16::MAX;
    a.step(&[]).unwrap();
    a.step(&[]).unwrap();
    assert_eq!(a.spawn(0, Side::Player, 0, 0, 9), Err(Error::InvalidSpawn));
    assert_eq!(a.hp(Id(0, 0)), None);
}

#[test]
fn rejection_leaves_the_whole_arena_unchanged() {
    let (mut a, p, e) = pair(9, 9);
    let q = a.spawn(2, Side::Player, 0, 0, 9).unwrap();
    for (actor, reason) in [
        (Id(255, 1), Error::StaleId),
        (Id(0, 2), Error::StaleId),
        (e, Error::EnemyControlled),
        (p, Error::DuplicateCommand),
    ] {
        let initial = a;
        assert_eq!(a.step(&[cmd(p, Right), cmd(actor, Attack)]), Err(reason));
        assert_eq!(a, initial);
    }
    a.tick = u32::MAX - 1;
    let initial = a;
    assert_eq!(
        a.step(&[cmd(p, Right), cmd(q, Dodge)]),
        Err(Error::TickLimit)
    );
    assert_eq!(a, initial);
    a.step(&[]).unwrap();
    let last = a;
    assert_eq!(a.step(&[]), Err(Error::TickLimit));
    assert_eq!(a, last);
}

#[test]
fn reordered_and_repeated_candidates_cannot_change_the_result() {
    let (mut a, p, _) = pair(3, 6);
    let q = a.spawn(2, Side::Player, 0, 0, 3).unwrap();
    a.step(&[cmd(q, Attack), cmd(p, Attack)]).unwrap();
    let expected = a.step(&[]).unwrap();
    let mut b = expected.before;
    let mut hits = b.candidates(b.tick).unwrap();
    assert_eq!(hits.len(), 4);
    assert_eq!(
        b.resolve(vec![hits[0]; CAPACITY + 1]),
        Err(Error::CandidateLimit)
    );
    assert_eq!(b, expected.before);
    hits.reverse();
    hits.extend_from_within(..);
    b.tick += 1;
    assert_eq!(b.resolve(hits).unwrap(), expected.events);
    assert_eq!(b, a);
}

#[test]
fn windup_shifts_both_windows_and_recovery_only_for_the_selected_enemy() {
    for delay in 1..=MAX_WINDUP {
        let mut arena = Arena::default();
        let p = arena.spawn(0, Side::Player, 1, 1, 200).unwrap();
        let e = arena
            .spawn_with_windup(1, Side::Enemy, 1, 2, 200, delay)
            .unwrap();
        let control = arena.spawn(2, Side::Enemy, 1, 2, 200).unwrap();
        let mut contacts = Vec::new();
        let mut other = Vec::new();
        let mut starts = Vec::new();
        let d = u32::from(delay);
        for t in 0..=d + 3 {
            let frame = arena.step(&[]).unwrap();
            if frame.commands.contains(&cmd(e, Attack)) {
                starts.push(t);
            }
            for event in frame.events {
                let Event::Hit(hit) = event else {
                    panic!("unexpected death")
                };
                assert_eq!(hit.target, p);
                if hit.attacker == control {
                    other.push(t);
                } else {
                    contacts.push((t, hit.window));
                }
            }
        }
        assert_eq!(contacts, [(d, 0), (d + 2, 1)]);
        assert_eq!(starts, [0, d + 3]);
        assert_eq!(
            other,
            (0..=d + 3).filter(|t| t % 2 == 1).collect::<Vec<_>>()
        );
    }
}
