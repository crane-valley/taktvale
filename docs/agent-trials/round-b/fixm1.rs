use taktvale_action::{Action, Arena, Command, Event, Hit, Side};

#[test]
fn a_sustained_contact_only_damages_once_per_window() {
    let mut arena = Arena::default();
    let player = arena.spawn(1, Side::Player, 5, 3, 12).unwrap();
    let enemy = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();
    let contact = |start, window| {
        Event::Hit(Hit {
            target: player,
            attacker: enemy,
            start,
            window,
        })
    };

    assert!(arena.step(&[]).unwrap().events.is_empty());
    assert_eq!(arena.step(&[]).unwrap().events, [contact(0, 0)]);
    assert_eq!(arena.hp(player), Some(9));

    assert!(
        arena.step(&[]).unwrap().events.is_empty(),
        "tick 2 repeated window 0"
    );
    assert_eq!(arena.hp(player), Some(9));

    assert_eq!(arena.step(&[]).unwrap().events, [contact(0, 1)]);
    assert_eq!(arena.hp(player), Some(6));

    let recovery = arena.step(&[]).unwrap();
    assert_eq!(
        recovery.commands,
        [Command {
            actor: enemy,
            action: Action::Attack,
        }]
    );
    assert!(recovery.events.is_empty());
    assert_eq!(arena.step(&[]).unwrap().events, [contact(4, 0)]);
    assert_eq!(arena.hp(player), Some(3));
}
