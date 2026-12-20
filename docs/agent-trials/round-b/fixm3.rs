use taktvale_action::{Arena, Event, Hit, Side};

#[test]
fn attack_hits_a_target_only_once_per_window() {
    let mut arena = Arena::default();
    let target = arena.spawn(1, Side::Player, 5, 3, 9).unwrap();
    let attacker = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();

    assert!(arena.step(&[]).unwrap().events.is_empty());
    let first_hit = Hit {
        target,
        attacker,
        start: 0,
        window: 0,
    };
    assert_eq!(arena.step(&[]).unwrap().events, vec![Event::Hit(first_hit)]);
    assert_eq!(arena.hp(target), Some(6));

    let repeated_contact = arena.step(&[]).unwrap();
    assert!(
        repeated_contact.events.is_empty(),
        "unexpected events at tick 2: {:?}",
        repeated_contact.events
    );
    assert_eq!(arena.hp(target), Some(6));

    let second_hit = Hit {
        window: 1,
        ..first_hit
    };
    assert_eq!(arena.step(&[]).unwrap().events, vec![Event::Hit(second_hit)]);
    assert_eq!(arena.hp(target), Some(3));
}
