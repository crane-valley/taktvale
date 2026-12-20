use taktvale_action::{Action, Arena, Command, Event, Hit, Side};

#[test]
fn crossfire_hits_the_same_target_once_per_attack_window() {
    let mut arena = Arena::default();
    let dodger = arena.spawn(0, Side::Player, 3, 3, 12).unwrap();
    let ally = arena.spawn(1, Side::Player, 5, 3, 6).unwrap();
    let enemy = arena.spawn(2, Side::Enemy, 4, 3, 12).unwrap();

    let opening = [
        Command {
            actor: dodger,
            action: Action::Dodge,
        },
        Command {
            actor: ally,
            action: Action::Attack,
        },
    ];
    let counterattack = [Command {
        actor: dodger,
        action: Action::Attack,
    }];
    let expected = [
        (None, Some(6)),
        (Some(0), Some(3)),
        (None, Some(3)),
        (Some(1), None),
        (None, None),
    ];

    for (tick, (window, hp)) in expected.into_iter().enumerate() {
        let inputs = match tick {
            0 => &opening[..],
            2 => &counterattack[..],
            _ => &[],
        };
        let frame = arena.step(inputs).unwrap();
        let contacts: Vec<_> = frame
            .events
            .into_iter()
            .filter_map(|event| match event {
                Event::Hit(hit) if hit.target == ally => Some(hit),
                _ => None,
            })
            .collect();
        let expected_hits: Vec<_> = window
            .map(|window| Hit {
                target: ally,
                attacker: enemy,
                start: 0,
                window,
            })
            .into_iter()
            .collect();
        assert_eq!(contacts, expected_hits, "contacts at tick {tick}");
        assert_eq!(arena.hp(ally), hp, "ally HP after tick {tick}");
    }
}
