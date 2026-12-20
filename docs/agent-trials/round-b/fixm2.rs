use taktvale_action::{Arena, Event, Hit, Side};

#[test]
fn attack_damages_a_target_once_in_each_window() {
    let mut arena = Arena::default();
    let player = arena.spawn(1, Side::Player, 5, 3, 12).unwrap();
    let enemy = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();

    assert!(arena.step(&[]).unwrap().events.is_empty());
    let first_contact = Hit {
        target: player,
        attacker: enemy,
        start: 0,
        window: 0,
    };
    assert_eq!(
        arena.step(&[]).unwrap().events,
        vec![Event::Hit(first_contact)]
    );
    assert_eq!(arena.hp(player), Some(9));

    assert!(arena.step(&[]).unwrap().events.is_empty());
    assert_eq!(arena.hp(player), Some(9));

    assert_eq!(
        arena.step(&[]).unwrap().events,
        vec![Event::Hit(Hit {
            window: 1,
            ..first_contact
        })]
    );
    assert_eq!(arena.hp(player), Some(6));
}
