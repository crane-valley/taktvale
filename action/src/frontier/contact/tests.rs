mod evasion;
use super::*;

fn record(mission: Mission, end: u32, mut edit: impl FnMut(u32, &mut Commands)) -> Save {
    let mut log = Journal::new(mission).unwrap();
    for t in 0..end {
        let mut orders = log.game().scripted();
        edit(t, &mut orders);
        log.step(orders).unwrap();
    }
    log.save()
}

fn sample() -> Mission {
    Mission::read(SAMPLE.as_bytes()).unwrap()
}

fn fork(button: Button) -> Save {
    record(sample(), 1040, |t, orders| {
        if t >= 954 {
            orders[3] = Input {
                button: match t {
                    954 => button,
                    1016 => Button::Dodge,
                    _ => Button::Wait,
                },
                ..Default::default()
            };
        }
    })
}

fn incoming(r: &Explanation) -> &Contact {
    r.contacts
        .iter()
        .find(|c| c.check.candidate.target == 3)
        .unwrap()
}

#[test]
fn an_earlier_swing_can_prevent_the_same_dodge() {
    let heavy = fork(Button::Heavy);
    let hit = heavy.explain(1020, false).unwrap();
    assert_eq!((hit.input, hit.fight_tick), (1019, 118));
    assert_eq!(incoming(&hit).check.result, Decision::Hit);
    assert_eq!(incoming(&hit).hp_removed, 24);
    assert_eq!(incoming(&hit).earlier_hit, None);
    let gate = hit.defence[3].last_attempt.unwrap();
    assert_eq!(gate.input, 1016);
    assert!(!gate.accepted);
    assert_eq!(
        gate.blocked,
        Some(Block::Swing {
            attack: Attack::Heavy,
            start_input: 954,
            release_input: 954 + heavy.mission.weapons.heavy.duration()
        })
    );
    let next = heavy.explain(1021, false).unwrap();
    assert_eq!(incoming(&next).check.result, Decision::AlreadyHit);
    assert_eq!(
        incoming(&next).earlier_hit,
        Some(Impact {
            boundary: 1020,
            zone: Zone::Body
        })
    );
    assert_eq!(incoming(&next).hp_removed, 0);

    let light = fork(Button::Light);
    let evaded = light.explain(1020, false).unwrap();
    assert_eq!(incoming(&evaded).window, incoming(&hit).window);
    assert_eq!(
        incoming(&evaded).check.candidate,
        incoming(&hit).check.candidate
    );
    assert_eq!(incoming(&evaded).check.result, Decision::Dodged);
    assert_eq!(incoming(&evaded).hp_removed, 0);
    assert_eq!(
        evaded.defence[3],
        Defence {
            last_attempt: Some(Attempt {
                input: 1016,
                accepted: true,
                blocked: None
            }),
            last_accepted_input: Some(1016),
            protected_until_exclusive: Some(1032),
            protected: true,
        }
    );
    assert!(light.explain(1032, false).unwrap().defence[3].protected);
    assert!(!light.explain(1033, false).unwrap().defence[3].protected);
}

#[test]
fn a_second_request_does_not_erase_the_accepted_interval() {
    let tape = record(sample(), 918, |t, orders| {
        if t >= 901 {
            orders[3] = Input {
                button: Button::Dodge,
                ..Default::default()
            };
        }
    });
    let active = tape.explain(917, false).unwrap().defence[3];
    assert_eq!(active.last_accepted_input, Some(901));
    assert!(active.protected);
    assert_eq!(
        active.last_attempt.unwrap().blocked,
        Some(Block::Dodging {
            until_exclusive: 917
        })
    );
    let cooling = tape.explain(918, false).unwrap().defence[3];
    assert_eq!(cooling.last_accepted_input, Some(901));
    assert!(!cooling.protected);
    assert_eq!(
        cooling.last_attempt.unwrap().blocked,
        Some(Block::Cooldown { ready_input: 941 })
    );
}

#[test]
fn read_stamina_before_regeneration_and_a_knockout_before_the_next_step() {
    let mut m = sample();
    m.weapons.light.cost = 100;
    let release = 901 + m.weapons.light.duration();
    let tape = record(m, release + 1, |t, orders| {
        if t >= 901 {
            orders[3] = Input {
                button: if t == 901 {
                    Button::Light
                } else {
                    Button::Dodge
                },
                ..Default::default()
            };
        }
    });
    assert_eq!(
        tape.explain(release + 1, false).unwrap().defence[3]
            .last_attempt
            .unwrap()
            .blocked,
        Some(Block::Stamina {
            available: 0,
            required: hunt::DODGE_COST
        })
    );
    let mut m = sample();
    m.boss.moves[0].damage = 100;
    let tape = record(m, 1021, |t, orders| {
        if t >= 954 {
            orders[3] = Input {
                button: match t {
                    954 => Button::Heavy,
                    1020 => Button::Dodge,
                    _ => Button::Wait,
                },
                ..Default::default()
            };
        }
    });
    assert_eq!(
        tape.explain(1021, false).unwrap().defence[3]
            .last_attempt
            .unwrap()
            .blocked,
        Some(Block::Down {
            recover_input: 1259
        })
    );
}

#[test]
fn read_the_starting_hp_in_strike_order_even_when_multiple_weapons_land() {
    let mut m = sample();
    m.boss.health = 1;
    let tape = record(m, 965, |_, _| {});
    let report = tape.explain(965, true).unwrap();
    assert_eq!(report.contacts.iter().map(|c| c.hp_removed).sum::<u32>(), 1);
    let first = report
        .contacts
        .iter()
        .find(|c| c.check.result == Decision::Hit)
        .unwrap();
    assert_eq!(first.check.candidate.zone, Zone::Shell);
    assert!(first.check.candidate.damage > 1);
    assert_eq!(
        first.window.open_input,
        first.window.start_input + u32::from(tape.mission.weapons.light.windup)
    );
    assert_eq!(first.hp_removed, 1);
    assert_eq!(report.nearby.last().unwrap().input, 964);
    assert_eq!(report.end_state, report.state);
}

#[test]
fn time_only_a_bounded_neighborhood_and_check_the_rest_of_the_tape() {
    let mut tape = fork(Button::Light);
    let plain = tape.explain(1020, false).unwrap();
    let mut measured = tape.explain(1020, true).unwrap();
    let timing = measured.timing.take().unwrap();
    assert_eq!(timing.len(), 17);
    assert_eq!(timing[8].input, 1019);
    assert_eq!(timing[8].checks, measured.contacts.len());
    assert_eq!(measured, plain);
    assert_eq!(plain.end_trace, tape.trace);
    assert_eq!(plain.end_state, tape.state);
    assert_eq!(plain.verified_end, tape.tick);
    let quiet = tape.explain(902, true).unwrap();
    assert_eq!(quiet.fight_tick, 0);
    assert!(quiet.contacts.is_empty());
    assert_eq!(quiet.nearby.first().unwrap().input, 901);
    assert_eq!(quiet.timing.unwrap().len(), 9);
    assert_eq!(tape.explain(0, false), Err("invalid_boundary"));
    assert_eq!(tape.explain(tape.tick + 1, true), Err("invalid_boundary"));
    assert_eq!(tape.explain(901, false), Err("not_a_combat_input"));
    tape.lanes[3].pop();
    tape.lanes[3].push('?');
    assert_eq!(tape.explain(1020, false), Err("invalid_lanes"));
}
