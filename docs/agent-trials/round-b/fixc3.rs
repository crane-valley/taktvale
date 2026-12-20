use taktvale_action::{Action, Arena, Command, Event, Hit, Side};

#[test]
fn crossfire_hits_each_target_once_per_attack_window() {
    let mut arena = Arena::default();
    let dodger = arena.spawn(0, Side::Player, 3, 3, 12).unwrap();
    let attacker = arena.spawn(1, Side::Player, 5, 3, 6).unwrap();
    let enemy = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();
    let hit = |attacker, target, start, window| {
        Event::Hit(Hit {
            target,
            attacker,
            start,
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
                actor: attacker,
                action: Action::Attack,
            },
        ])
        .unwrap();
    assert_eq!(
        arena.step(&[]).unwrap().events,
        [hit(enemy, attacker, 0, 0), hit(attacker, enemy, 0, 0)]
    );
    let second_tick = arena
        .step(&[Command {
            actor: dodger,
            action: Action::Attack,
        }])
        .unwrap();
    assert_eq!(second_tick.events, [hit(enemy, dodger, 0, 0)]);
    assert_eq!(arena.hp(attacker), Some(3));

    assert_eq!(
        arena.step(&[]).unwrap().events,
        [
            hit(enemy, dodger, 0, 1),
            hit(enemy, attacker, 0, 1),
            hit(dodger, enemy, 2, 0),
            hit(attacker, enemy, 0, 1),
            Event::Death(attacker),
        ]
    );
}
