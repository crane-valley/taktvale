use super::super::evasion::{Change, Evasion, Outcome, Policy};
use super::*;

fn swing(end: u32, heavy: bool, repeat: bool, dodge: bool) -> Save {
    let mut mission = sample();
    mission.rules = 1;
    record(mission, end, |t, orders| {
        if t >= 954 {
            orders[3] = Input {
                button: match t {
                    954 if heavy => Button::Heavy,
                    955..=996 if heavy && repeat => Button::Heavy,
                    1016 if dodge => Button::Dodge,
                    _ => Button::Wait,
                },
                ..Default::default()
            };
        }
    })
}

fn validate(tape: &Save, solution: &Evasion) {
    let trial = solution.trials[solution.selected.unwrap()];
    assert_eq!(trial.outcome, Outcome::Evaded);
    assert!(trial.attempt.unwrap().accepted);
    assert_eq!(trial.at_contact, Some(Decision::Dodged));
    assert_eq!(trial.first_damage_input, None);
    let save = solution.save.as_ref().unwrap();
    let bytes = serde_json::to_vec(save).unwrap();
    let restored = Save::read(&bytes).unwrap();
    assert_eq!(restored.verify().unwrap().save(), *save);
    assert_eq!(save.mission, tape.mission);
    assert_eq!(save.tick, solution.original.window.close_exclusive);
    let slot = usize::from(solution.slot);
    let mut changes = Vec::new();
    for t in 0..save.tick {
        let before = tape.at(t).unwrap();
        let mut after = save.at(t).unwrap();
        if after[slot].button != before[slot].button {
            changes.push(Change {
                input: t,
                before: before[slot].button,
                after: after[slot].button,
            });
            after[slot].button = before[slot].button;
        }
        assert_eq!(before, after, "other inputs changed at {t}");
    }
    assert_eq!(changes, solution.changes);
    assert_eq!(changes.len(), trial.edits as usize);
    let impact = save.explain(solution.boundary, false).unwrap();
    assert_eq!(incoming(&impact).check.result, Decision::Dodged);
    let mut log = Journal::new(save.mission.clone()).unwrap();
    for t in 0..save.tick {
        let events = log.step(save.at(t).unwrap()).unwrap();
        if t >= changes[0].input {
            assert!(
                events
                    .combat
                    .unwrap()
                    .strikes
                    .iter()
                    .all(|h| h.target != solution.slot)
            );
        }
    }
    assert_eq!(log.save(), *save);
}

#[test]
fn one_earlier_button_unlocks_the_requested_input() {
    let source = swing(1052, true, false, true);
    let result = source.evade(1020, 3).unwrap();
    validate(&source, &result);
    assert_eq!(result.original.hp_removed, 24);
    assert_eq!(result.original.window.close_exclusive, 1045);
    assert_eq!(result.recorded_until_exclusive, 1045);
    let direct: Vec<_> = result
        .trials
        .iter()
        .filter(|t| t.plan.policy == Policy::Press)
        .collect();
    assert_eq!(direct.len(), 16);
    assert_eq!(direct[0].plan.input, 1004);
    assert_eq!(direct[15].plan.input, 1019);
    assert!(direct.iter().all(|t| matches!(
        t.attempt.unwrap().blocked,
        Some(Block::Swing {
            start_input: 954,
            release_input: 1027,
            ..
        })
    )));
    assert_eq!(
        result.changes,
        [Change {
            input: 954,
            before: Button::Heavy,
            after: Button::Light
        }]
    );
    let plan = result.trials[result.selected.unwrap()].plan;
    assert_eq!(plan.input, 1016);
    assert_eq!(plan.policy, Policy::Lighten { start_input: 954 });
    assert_eq!(source.evade(1020, 3).unwrap(), result);
}

#[test]
fn a_held_attack_can_start_again_after_the_shorter_swing() {
    let tape = swing(1045, true, true, false);
    let result = tape.evade(1020, 3).unwrap();
    validate(&tape, &result);
    let selected = result.trials[result.selected.unwrap()];
    assert_eq!(
        selected.plan.policy,
        Policy::LightOnce {
            start_input: 954,
            release_input: 987
        }
    );
    assert_eq!(selected.edits, 12);
    assert_eq!(selected.plan.input, 1019);
    assert!(
        result
            .trials
            .iter()
            .any(|t| matches!(t.plan.policy, Policy::Lighten { .. })
                && matches!(
                    t.attempt.unwrap().blocked,
                    Some(Block::Swing {
                        start_input: 987,
                        ..
                    })
                ))
    );
    assert!(
        result
            .trials
            .iter()
            .any(|t| t.at_contact == Some(Decision::Dodged)
                && t.outcome == Outcome::OtherDamage
                && t.first_damage_input.is_some_and(|i| i > 1019))
    );
}

#[test]
fn an_open_dodge_needs_only_one_edit_and_a_full_recording() {
    let tape = swing(1045, false, false, false);
    let result = tape.evade(1020, 3).unwrap();
    validate(&tape, &result);
    assert_eq!(result.trials.len(), 16);
    assert_eq!(
        result.changes,
        [Change {
            input: 1019,
            before: Button::Wait,
            after: Button::Dodge
        }]
    );
    for stop in [1020, 1044] {
        let clipped = swing(stop, false, false, false);
        let pending = clipped.evade(1020, 3).unwrap();
        assert!(
            pending
                .trials
                .iter()
                .any(|t| t.outcome == Outcome::Truncated)
        );
        assert!(pending.save.is_none() && pending.selected.is_none() && pending.changes.is_empty());
        assert_eq!(pending.recorded_until_exclusive, stop);
    }
}

#[test]
fn an_earlier_dodge_can_block_all_trials() {
    let mut mission = sample();
    mission.rules = 1;
    let tape = record(mission, 1045, |t, orders| {
        if t >= 954 {
            orders[3] = Input {
                button: if t == 997 {
                    Button::Dodge
                } else {
                    Button::Wait
                },
                ..Default::default()
            };
        }
    });
    let result = tape.evade(1020, 3).unwrap();
    assert_eq!(result.trials.len(), 16);
    assert!(result.trials.iter().all(|t| {
        t.outcome == Outcome::Blocked
            && matches!(
                t.attempt.unwrap().blocked,
                Some(Block::Dodging { .. } | Block::Cooldown { .. })
            )
    }));
    assert!(result.save.is_none() && result.selected.is_none() && result.changes.is_empty());
}

#[test]
fn reject_an_untrusted_suffix_and_unrelated_contacts() {
    let mut tape = swing(1060, true, false, false);
    for (boundary, slot, code) in [
        (0, 3, "invalid_boundary"),
        (901, 3, "not_a_combat_input"),
        (964, 3, "not_a_received_hit"),
        (1021, 3, "not_a_received_hit"),
        (1020, 4, "invalid_slot"),
    ] {
        assert_eq!(tape.evade(boundary, slot), Err(code));
    }
    tape.lanes[2].replace_range(1059..1060, "!");
    assert_eq!(tape.evade(1020, 3), Err("invalid_lanes"));
}
