use taktvale_action::{Arena, Event, Side};

#[test]
fn separate_targets_and_windows() {
    for windup in [1, 3, 8] {
        let mut arena = Arena::default();
        let a = arena.spawn(3, Side::Player, 9, 9, 33).unwrap();
        let b = arena.spawn(1, Side::Player, 8, 9, 33).unwrap();
        let enemy = arena.spawn_with_windup(0, Side::Enemy, 9, 8, 77, windup).unwrap();
        for tick in 0..=windup + 3 {
            let events = arena.step(&[]).unwrap().events;
            let second = tick == windup + 2;
            let expected = tick == windup || second;
            assert_eq!(events.len(), if expected { 2 } else { 0 });
            for target in [a, b] {
                let count = events.iter().filter(|e| matches!(e, Event::Hit(h)
                    if h.start == 0 && h.attacker == enemy && h.target == target
                    && h.window == u8::from(second))).count();
                assert_eq!(count, usize::from(expected));
                let damage = 3 * (u8::from(tick >= windup) + u8::from(tick >= windup + 2));
                assert_eq!(arena.hp(target), Some(33 - damage));
            }
        }
    }
}
