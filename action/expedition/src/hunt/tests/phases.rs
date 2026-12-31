use super::*;
use serde_json::{Value, json};

fn plan() -> PhasePlan {
    PhasePlan {
        opening: vec![0, 0, 1],
        shifts: vec![
            Shift {
                at_hp: 1800,
                cycle: vec![2, 1, 2],
            },
            Shift {
                at_hp: 800,
                cycle: vec![1, 1, 0],
            },
        ],
    }
}

fn script() -> Script {
    let mut spec = Script::read(SAMPLE.as_bytes()).unwrap();
    spec.rules = 3;
    spec.boss.phases = Some(plan());
    spec
}

#[test]
fn rules_require_an_explicit_plan_and_validate_each_reference() {
    let valid = serde_json::to_value(script()).unwrap();
    let read = |v: &Value| Script::read(&serde_json::to_vec(v).unwrap());
    assert_eq!(read(&valid).unwrap(), script());
    for rule in [1, 2] {
        let mut v = valid.clone();
        v["rules"] = json!(rule);
        assert_eq!(read(&v), Err(Error::PhaseRules));
        v["boss"]["phases"] = Value::Null;
        assert_eq!(read(&v), Err(Error::Json));
    }
    let mut v = valid.clone();
    v["boss"].as_object_mut().unwrap().remove("phases");
    assert_eq!(read(&v), Err(Error::PhaseRules));
    for invalid in [
        json!([]),
        json!([3]),
        json!([0, 2, 255]),
        json!(vec![0; MAX_CYCLE + 1]),
    ] {
        for pointer in ["/boss/phases/opening", "/boss/phases/shifts/1/cycle"] {
            let mut v = valid.clone();
            *v.pointer_mut(pointer).unwrap() = invalid.clone();
            assert_eq!(read(&v), Err(Error::Cycle));
        }
    }
    for thresholds in [
        vec![],
        vec![0],
        vec![2600],
        vec![2601],
        vec![900, 900],
        vec![500, 1200],
        vec![10, 9, 8, 7, 6],
    ] {
        let mut v = valid.clone();
        v["boss"]["phases"]["shifts"] = Value::Array(
            thresholds
                .into_iter()
                .map(|hp| json!({"at_hp":hp,"cycle":[2,0]}))
                .collect(),
        );
        assert_eq!(read(&v), Err(Error::PhaseThreshold));
    }
    for pointer in ["/boss/phases", "/boss/phases/shifts/1"] {
        let mut v = valid.clone();
        v.pointer_mut(pointer).unwrap()["extra"] = json!(true);
        assert_eq!(read(&v), Err(Error::Json));
    }
}

#[test]
fn started_cast_keeps_its_move_mark_and_full_recovery_across_a_threshold() {
    let h = Hunt::new(script()).unwrap();
    let mut s = *h.state();
    s.tick = s.boss.next;
    s.boss.hp = 1801;
    h.advance_boss(&mut s);
    let started = s.boss.cast.unwrap();
    let rotation = s.boss.rotation.unwrap();
    assert_eq!(
        (started.index, rotation.phase, rotation.entry_hp),
        (0, 0, 1801)
    );
    let end = started.start + h.pattern(0).duration();
    s.boss.hp = 1800;
    for tick in started.start + 1..end {
        s.tick = tick;
        h.advance_boss(&mut s);
        assert_eq!(s.boss.cast, Some(started));
        assert_eq!(s.boss.rotation, Some(rotation));
    }
    s.tick = end;
    h.advance_boss(&mut s);
    assert_eq!(s.boss.cast, None);
    assert_eq!(s.boss.next, end + u32::from(h.script.boss.approach));
    s.tick = s.boss.next;
    h.advance_boss(&mut s);
    let next = s.boss.cast.unwrap();
    assert_eq!(
        (s.boss.pattern, next.index, h.pattern(next.index).kind),
        (2, 2, Pattern::Ripple)
    );
    assert_eq!(
        s.boss.rotation,
        Some(Rotation {
            phase: 1,
            turn: 0,
            since: s.tick,
            entry_hp: 1800
        })
    );
}

#[test]
fn crossing_two_thresholds_skips_a_cycle_and_wraps_only_the_chosen_list() {
    let spec = script();
    let mut boss = Hunt::start_boss(&spec, 0);
    for (i, (hp, phase, turn, slot)) in [
        (2600, 0, 0, 0),
        (2300, 0, 1, 0),
        (2000, 0, 2, 1),
        (1900, 0, 3, 0),
        (800, 2, 0, 1),
        (799, 2, 1, 1),
        (640, 2, 2, 0),
        (10, 2, 3, 1),
    ]
    .into_iter()
    .enumerate()
    {
        boss.hp = hp;
        assert_eq!(spec.boss.select(&mut boss, i as u32), slot);
        let chosen = boss.rotation.unwrap();
        assert_eq!((chosen.phase, chosen.turn), (phase, turn));
        if phase == 2 {
            assert_eq!((chosen.since, chosen.entry_hp), (4, 800));
        }
    }
}

#[test]
fn next_round_discards_the_previous_cycle_even_after_a_lethal_hit() {
    let mut spec = script();
    spec.repeat = true;
    let mut h = Hunt::new(spec).unwrap();
    h.state.boss.hp = 10;
    h.state.tick = h.state.boss.next;
    h.step(Orders::default()).unwrap();
    assert_eq!(h.state.boss.rotation.unwrap().phase, 2);
    h.state.boss.hp = 0;
    h.state.rest_until = h.state.tick + 1;
    h.step(Orders::default()).unwrap();
    assert_eq!(h.state.boss.rotation.unwrap().phase, 2);
    h.step(Orders::default()).unwrap();
    assert_eq!(h.state.boss.rotation, None);
    assert_eq!(h.state.boss.pattern, 0);
    assert_eq!(h.state.boss.hp, h.script.boss.health);
    h.state.tick = h.state.boss.next;
    h.step(Orders::default()).unwrap();
    assert_eq!(h.state.boss.rotation.unwrap().phase, 0);
    assert_eq!(h.state.boss.cast.unwrap().index, 0);
}

#[test]
fn prior_rules_preserve_the_script_and_every_step_of_the_trace() {
    for (rules, encounter, trace) in [
        (
            1,
            "69a25e262f1c0ee1f04e76719cb493c98e67d5cf67cba855f1a5afba5f9f14f4",
            "3ca8240eda0ae3ebb10103beae6c43c8b78b9233c83b4c9877abc3ab4fdebdfc",
        ),
        (
            2,
            "c89d099e6d0cb3d9c8eb09a1d131c7d0675a8f727d4ffce442d758d1842e0439",
            "f3074edf0730bee5f9e63dcd70bf6560f5839e4344d6c0e502fa9a0299c77ff3",
        ),
    ] {
        let mut spec = Script::read(SAMPLE.as_bytes()).unwrap();
        spec.rules = rules;
        assert_eq!(spec.digest(), encounter);
        let mut h = Hunt::new(spec).unwrap();
        let mut log = Transcript::new(&h);
        for _ in 0..h.script.ticks {
            let orders = h.scripted();
            let e = h.step(orders).unwrap();
            log.add(orders, h.state(), &e);
        }
        assert_eq!(log.digest(), trace);
        assert!(
            serde_json::to_value(log.summary())
                .unwrap()
                .get("phases")
                .is_none()
        );
    }
}
