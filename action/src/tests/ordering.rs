use super::*;

fn permutations<T>(values: &mut [T], start: usize, visit: &mut impl FnMut(&[T])) {
    if start == values.len() {
        visit(values);
        return;
    }
    for i in start..values.len() {
        values.swap(start, i);
        permutations(values, start + 1, visit);
        values.swap(start, i);
    }
}

fn exchange(order: &[u8]) -> Vec<Frame> {
    let mut arena = Arena::default();
    let mut commands = Vec::new();
    for &slot in order {
        let side = if slot % 2 == 0 {
            Side::Player
        } else {
            Side::Enemy
        };
        let id = arena.spawn(slot, side, slot % 2, slot / 2, 12).unwrap();
        if side == Side::Player {
            commands.push(cmd(id, Attack));
        }
    }
    let mut frames = vec![arena.step(&commands).unwrap()];
    for _ in 0..3 {
        frames.push(arena.step(&[]).unwrap());
    }
    frames
}

#[test]
fn all_roster_and_contact_orders_preserve_the_exchange() {
    let mut slots = [0, 1, 2, 3];
    let reference = exchange(&slots);
    let mut rosters = 0;
    permutations(&mut slots, 0, &mut |order| {
        let frames = exchange(order);
        assert_eq!(frames, reference);
        assert_eq!(
            serde_json::to_vec(&frames).unwrap(),
            serde_json::to_vec(&reference).unwrap()
        );
        rosters += 1;
    });
    assert_eq!(rosters, 24);
    assert!(reference[2].events.is_empty());
    for (tick, window) in [(1, 0), (3, 1)] {
        let frame = &reference[tick];
        let mut expected = Vec::new();
        for target in 0..4 {
            for attacker in 0..4 {
                if target % 2 != attacker % 2 {
                    expected.push(Event::Hit(Hit {
                        target: Id(target, 1),
                        attacker: Id(attacker, 1),
                        start: 0,
                        window,
                    }));
                }
            }
        }
        if window == 1 {
            expected.extend((0..4).map(|i| Event::Death(Id(i, 1))));
        }
        assert_eq!(frame.events, expected);
        let mut hits = frame.before.candidates(frame.before.tick).unwrap();
        assert_eq!(hits.len(), 8);
        let mut orders = 0;
        permutations(&mut hits, 0, &mut |order| {
            let mut state = frame.before;
            // Resolve receives the advanced clock and the previous snapshot's contacts.
            state.tick += 1;
            assert_eq!(state.resolve(order.to_vec()).unwrap(), expected);
            assert_eq!(state, frame.after);
            orders += 1;
        });
        assert_eq!(orders, 40_320);
    }
}
