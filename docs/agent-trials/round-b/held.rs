use taktvale_action::{Arena, Event, Side};

#[test]
fn independent_attackers_on_one_target() {
    for windup in [2, 4, 7] {
        let mut arena = Arena::default();
        let player = arena.spawn(3, Side::Player, 9, 9, 90).unwrap();
        let attackers = [0, 2].map(|slot| {
            arena
                .spawn_with_windup(slot, Side::Enemy, 9 + slot / 2, 8, 77, windup)
                .unwrap()
        });
        for tick in 0..=windup + 3 {
            let events = arena.step(&[]).unwrap().events;
            let second = tick == windup + 2;
            let expected = tick == windup || second;
            assert_eq!(events.len(), if expected { 2 } else { 0 });
            for attacker in attackers {
                let count = events.iter().filter(|e| matches!(e, Event::Hit(h)
                    if h.start == 0 && h.attacker == attacker && h.target == player
                    && h.window == u8::from(second))).count();
                assert_eq!(count, usize::from(expected));
            }
            let damage = 6 * (u8::from(tick >= windup) + u8::from(tick >= windup + 2));
            assert_eq!(arena.hp(player), Some(90 - damage));
        }
    }
}
