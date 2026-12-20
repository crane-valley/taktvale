use taktvale_action::{Action, Arena, Command, Event, Hit, Side};

#[test]
fn crossfire_applies_damage_once_per_target_in_each_window() {
    let mut arena = Arena::default();
    let dodger = arena.spawn(0, Side::Player, 3, 3, 12).unwrap();
    let striker = arena.spawn(1, Side::Player, 5, 3, 6).unwrap();
    let enemy = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();

    arena
        .step(&[
            Command {
                actor: dodger,
                action: Action::Dodge,
            },
            Command {
                actor: striker,
                action: Action::Attack,
            },
        ])
        .unwrap();

    let enemy_contact = Hit {
        attacker: enemy,
        target: striker,
        start: 0,
        window: 0,
    };
    let tick_one = arena.step(&[]).unwrap();
    assert!(tick_one.events.contains(&Event::Hit(enemy_contact)));
    assert_eq!(arena.hp(striker), Some(3));

    let tick_two = arena
        .step(&[Command {
            actor: dodger,
            action: Action::Attack,
        }])
        .unwrap();
    assert_eq!(
        tick_two.events,
        [Event::Hit(Hit {
            target: dodger,
            ..enemy_contact
        })],
        "tick 2 must allow first contact after the dodge and suppress repeat contacts"
    );
    assert_eq!(arena.hp(striker), Some(3));

    let tick_three = arena.step(&[]).unwrap();
    assert!(tick_three.events.contains(&Event::Hit(Hit {
        window: 1,
        ..enemy_contact
    })));
    assert!(tick_three.events.contains(&Event::Hit(Hit {
        attacker: striker,
        target: enemy,
        start: 0,
        window: 1,
    })));
    assert!(tick_three.events.contains(&Event::Death(striker)));

    assert!(arena.step(&[]).unwrap().events.is_empty());
    assert!(arena.step(&[]).unwrap().events.contains(&Event::Death(enemy)));
    assert_eq!(arena.hp(dodger), Some(3));
}
