use taktvale_action::{Action, Arena, Command, Event, Hit, Side};

#[test]
fn an_attack_damages_each_target_once_per_window() {
    let mut arena = Arena::default();
    let attacker = arena.spawn(0, Side::Player, 3, 3, 12).unwrap();
    let target = arena.spawn(1, Side::Enemy, 4, 3, 12).unwrap();
    let hit = Hit {
        target,
        attacker,
        start: 0,
        window: 0,
    };

    arena
        .step(&[Command {
            actor: attacker,
            action: Action::Attack,
        }])
        .unwrap();

    let first_contact = arena.step(&[]).unwrap();
    assert!(first_contact.events.contains(&Event::Hit(hit)));
    assert_eq!(arena.hp(target), Some(9));

    let same_window = arena.step(&[]).unwrap();
    assert!(same_window.events.is_empty(), "{:?}", same_window.events);
    assert_eq!(arena.hp(target), Some(9));

    let next_window = arena.step(&[]).unwrap();
    assert!(next_window.events.contains(&Event::Hit(Hit {
        window: 1,
        ..hit
    })));
    assert_eq!(arena.hp(target), Some(6));
}
