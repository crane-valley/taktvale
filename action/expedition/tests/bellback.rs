use std::collections::BTreeSet;
use taktvale_expedition::hunt::*;

fn sample() -> Script {
    Script::read(SAMPLE.as_bytes()).unwrap()
}

#[test]
fn four_slots_replay_every_tick_with_the_same_ledger() {
    for rules in [1, 2] {
        replay_with_ledger(rules);
    }
}

fn replay_with_ledger(rules: u8) {
    let mut script = sample();
    script.rules = rules;
    let mut h = Hunt::new(script.clone()).unwrap();
    let mut mirror = Hunt::new(script).unwrap();
    let mut transcript = Transcript::new(&h);
    let mut hits = BTreeSet::new();
    let mut awards = BTreeSet::new();
    let mut rejects = [0; 3];
    let mut two_windows = false;
    for t in 0..h.script().ticks {
        let orders = h.scripted();
        let events = h.step(orders).unwrap();
        let (observed, checks) = mirror.inspect(orders).unwrap();
        assert_eq!(observed, events);
        assert_eq!(h.state(), mirror.state());
        transcript.add(orders, h.state(), &events);
        assert!(checks.len() <= 12);
        assert_eq!(
            events.strikes,
            checks
                .iter()
                .filter(|c| c.result == Decision::Hit)
                .map(|c| c.candidate)
                .collect::<Vec<_>>()
        );
        for c in checks {
            assert_eq!(
                c.distance_squared > c.threshold_squared,
                c.result == Decision::Miss
            );
            match c.result {
                Decision::Miss => rejects[0] += 1,
                Decision::Dodged => rejects[1] += 1,
                Decision::AlreadyHit => rejects[2] += 1,
                Decision::Hit => {}
            }
        }
        for hit in &events.strikes {
            let key = (hit.attacker, hit.target, hit.start, hit.window);
            assert!(hits.insert(key), "duplicate at {t}");
            if hit.window == 2 && hits.contains(&(hit.attacker, hit.target, hit.start, 1)) {
                two_windows = true
            }
        }
        for reward in &events.rewards {
            assert!(awards.insert((reward.round, reward.slot)));
            assert!(events.defeat);
            assert_eq!(
                h.state().members[reward.slot as usize].rewards,
                reward.count
            );
        }
    }
    let s = transcript.summary();
    if rules == 1 {
        assert_eq!(
            (
                s.first_contact,
                s.first_incoming,
                s.first_group,
                s.first_defeat
            ),
            (Some(62), Some(118), Some(142), Some(2620))
        );
        assert_eq!(s.returns, s.down);
        assert!(rejects.iter().all(|n| *n > 0), "{rejects:?}");
        assert_eq!(
            transcript.digest(),
            "3ca8240eda0ae3ebb10103beae6c43c8b78b9233c83b4c9877abc3ab4fdebdfc"
        );
    } else {
        assert_eq!(
            (
                s.first_contact,
                s.first_incoming,
                s.first_group,
                s.first_defeat
            ),
            (Some(63), Some(118), Some(86), Some(2259))
        );
        assert_eq!(
            transcript.digest(),
            "f3074edf0730bee5f9e63dcd70bf6560f5839e4344d6c0e502fa9a0299c77ff3"
        );
        assert_eq!(s.dodges, 5);
    }
    assert_eq!(s.awards, [1; 4]);
    assert_eq!(
        (s.departures, s.rejoins, h.state().members[2].generation),
        (1, 1, 2)
    );
    assert!(
        two_windows && rejects[0] > 0 && rejects[2] > 0,
        "{rejects:?}"
    );
    let still_down = h.state().members.iter().filter(|p| p.hp == 0).count() as u32;
    assert!(s.returns > 0 && s.returns + still_down == s.down && s.crown_hits > 0);
    let old = *h.state();
    assert_eq!(h.step(Orders::default()), Err(Error::Finished));
    assert_eq!(h.state(), &old);
}

#[test]
fn a_bad_order_or_unbounded_schedule_cannot_commit() {
    let mut h = Hunt::new(sample()).unwrap();
    let before = *h.state();
    let mut input = h.scripted();
    input.online[0] = false;
    input.commands[3].x = -2;
    assert_eq!(h.step(input), Err(Error::Input));
    assert_eq!(h.state(), &before);
    let mut bad = sample();
    bad.boss.moves[1].active = 1;
    assert!(matches!(Hunt::new(bad), Err(Error::Creature)));
    for window in [-1, 0, 2, 9, i64::MAX] {
        let mut bad = sample();
        bad.weapons.light.path[0][0] = window;
        assert!(matches!(Hunt::new(bad), Err(Error::Weapon)));
    }
    let mut bad = sample();
    bad.weapons.heavy.path[1][1] = i64::MIN;
    assert!(matches!(Hunt::new(bad), Err(Error::Weapon)));
    let mut bad = sample();
    bad.offline.push(bad.offline[0]);
    assert!(matches!(Hunt::new(bad), Err(Error::Schedule)));
    let mut bad = sample();
    bad.offline[0].ticks = u32::MAX;
    assert!(matches!(Hunt::new(bad), Err(Error::Schedule)));
    let mut bad = sample();
    bad.ticks = MAX_TICKS + 1;
    assert!(matches!(Hunt::new(bad), Err(Error::Ticks)));
    assert_eq!(Script::read(&vec![0; MAX_BYTES + 1]), Err(Error::Size));
}

#[test]
fn schedules_are_canonical_and_disconnected_seats_cannot_move() {
    let mut a = sample();
    let row = Override {
        slot: 2,
        tick: 0,
        ticks: 24,
        command: Command {
            x: 1,
            z: 0,
            button: Button::Jump,
        },
    };
    a.overrides.push(row);
    a.overrides.push(Override { slot: 1, ..row });
    a.offline.push(Offline {
        slot: 2,
        tick: 0,
        ticks: 24,
    });
    let mut b = a.clone();
    a.offline.reverse();
    b.overrides.reverse();
    let mut one = Hunt::new(a).unwrap();
    let mut two = Hunt::new(b).unwrap();
    assert_eq!(one.script().digest(), two.script().digest());
    let start = one.state().members[2].body;
    for _ in 0..24 {
        let mut o = one.scripted();
        assert_eq!(o.commands[2], Command::default());
        let expected = one.step(o).unwrap();
        o.commands[2] = row.command;
        assert_eq!(two.step(o).unwrap(), expected);
        assert_eq!(two.state(), one.state());
        assert_eq!(two.state().members[2].body, start);
    }
    assert_ne!(two.state().members[1].body.feet().world()[1], 0);
    assert_eq!(two.step(two.scripted()).unwrap().joined, [2]);
    assert_eq!(two.state().members[2].generation, 2);
}
