use taktvale_action::{Action, Arena, Command, Event, Hit, Side};

#[test]
fn crossfire_enemy_hits_each_target_once_per_window() {
    let mut arena = Arena::default();
    let dodger = arena.spawn(0, Side::Player, 3, 3, 12).unwrap();
    let partner = arena.spawn(1, Side::Player, 5, 3, 6).unwrap();
    let enemy = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();
    let enemy_hit = |target, window| {
        Event::Hit(Hit {
            target,
            attacker: enemy,
            start: 0,
            window,
        })
    };

    arena
        .step(&[
            Command {
                actor: dodger,
                action: Action::Dodge,
            },
            Command {
                actor: partner,
                action: Action::Attack,
            },
        ])
        .unwrap();

    let first_contact = arena.step(&[]).unwrap();
    assert_eq!(
        first_contact.events,
        [
            enemy_hit(partner, 0),
            Event::Hit(Hit {
                target: enemy,
                attacker: partner,
                start: 0,
                window: 0,
            }),
        ]
    );
    assert_eq!(arena.hp(partner), Some(3));
    assert_eq!(arena.hp(dodger), Some(12));

    let last_tick_in_first_window = arena
        .step(&[Command {
            actor: dodger,
            action: Action::Attack,
        }])
        .unwrap();
    assert_eq!(last_tick_in_first_window.events, [enemy_hit(dodger, 0)]);
    assert_eq!(arena.hp(partner), Some(3));
    assert_eq!(arena.hp(dodger), Some(9));

    let second_window = arena.step(&[]).unwrap();
    assert_eq!(
        second_window.events,
        [
            enemy_hit(dodger, 1),
            enemy_hit(partner, 1),
            Event::Hit(Hit {
                target: enemy,
                attacker: dodger,
                start: 2,
                window: 0,
            }),
            Event::Hit(Hit {
                target: enemy,
                attacker: partner,
                start: 0,
                window: 1,
            }),
            Event::Death(partner),
        ]
    );
    assert_eq!(arena.hp(partner), None);
    assert_eq!(arena.hp(dodger), Some(6));
    assert_eq!(arena.hp(enemy), Some(3));
}
