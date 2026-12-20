use super::*;

#[test]
fn simultaneous_knockdowns_and_offline_credit_survive_until_rejoin() {
    let mut h = Hunt::read(SAMPLE.as_bytes()).unwrap();
    let tick = 200;
    let point = [0, 0, 12000];
    let strike = h.pattern(1);
    let start = tick - u32::from(strike.windup + strike.active - 1);
    let windup = u32::from(h.weapon(false).windup);
    let s = &mut h.state;
    s.tick = tick;
    s.boss.hp = 1;
    s.boss.cast = Some(Cast {
        start,
        index: 1,
        mark: point,
        hit: 0,
    });
    for m in &mut s.members[..2] {
        m.hp = 1;
        m.body = h.space.spawn(point).unwrap();
        m.swing = Some(Swing {
            start: tick - windup,
            heavy: false,
            aim: NORTH,
            hit: 0,
        });
    }
    let mut orders = Orders::default();
    orders.online[1] = false;
    let event = h.step(orders).unwrap();
    assert!(event.defeat);
    assert_eq!(event.down, [0, 1]);
    assert_eq!(event.departed, [1]);
    assert_eq!(event.strikes.len(), 4);
    assert_eq!(
        event.rewards,
        [
            Reward {
                round: 1,
                slot: 0,
                count: 1
            },
            Reward {
                round: 1,
                slot: 1,
                count: 1
            },
        ]
    );
    let e = h.step(Orders::default()).unwrap();
    assert_eq!(e.joined, [1]);
    assert_eq!(h.state.members[1].generation, 2);
    assert!(e.rewards.is_empty());
    for _ in 0..REST {
        assert_eq!(h.step(Orders::default()).unwrap(), Events::default())
    }
    assert_eq!(h.state.members.map(|m| m.rewards), [1, 1, 0, 0]);
}

#[test]
fn controlled_dodge_protects_exactly_sixteen_samples() {
    let mut h = Hunt::read(SAMPLE.as_bytes()).unwrap();
    h.script.boss.moves[0] = Move {
        kind: Pattern::Ripple,
        active: 45,
        reach: 128,
        radius: 8192,
        windup: 1,
        recovery: 5,
        damage: 10,
    };
    h.state.tick = 20;
    h.state.boss.cast = Some(Cast {
        start: 19,
        index: 0,
        mark: [0; 3],
        hit: 0,
    });
    h.state.members[0].body = h.space.spawn([0, 0, 4100]).unwrap();
    let mut orders = Orders::default();
    orders.commands[0].button = Button::Dodge;
    for t in 0..DODGE_TICKS {
        let (e, checks) = h.inspect(orders).unwrap();
        assert_eq!(e.dodges.len(), usize::from(t == 0));
        assert_eq!(checks[0].result, Decision::Dodged);
        assert_eq!(h.state.members[0].hp, 100);
    }
    let (e, checks) = h.inspect(orders).unwrap();
    assert_eq!(checks[0].result, Decision::Hit);
    assert_eq!(e.strikes.len(), 1);
    assert_eq!(h.state.members[0].hp, 90);
    assert_eq!(h.inspect(orders).unwrap().1[0].result, Decision::AlreadyHit);
}

#[test]
fn repeat_retains_awards_but_clears_damage_participation() {
    let mut h = Hunt::read(SAMPLE.as_bytes()).unwrap();
    h.script.repeat = true;
    h.script.boss.health = 1;
    h.state.boss.hp = 1;
    loop {
        if h.step(h.scripted()).unwrap().defeat {
            break;
        }
    }
    let next = h.state.rest_until;
    assert_eq!(h.state.members[0].rewards, 1);
    while h.state.tick < next {
        assert!(h.step(Orders::default()).unwrap().rewards.is_empty())
    }
    assert_eq!(h.state.round, 1);
    h.step(Orders::default()).unwrap();
    assert_eq!(h.state.round, 2);
    assert_eq!(h.state.members.map(|m| m.rewards), [1, 0, 0, 0]);
    assert!(
        h.state
            .members
            .iter()
            .all(|m| !m.contributed && m.hp == 100)
    );
}
