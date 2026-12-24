use super::*;

fn mission() -> Mission {
    Mission::read(SAMPLE.as_bytes()).unwrap()
}
fn complete(g: &mut Game) {
    while !g.finished() {
        g.step(g.scripted()).unwrap();
    }
}
fn use_all() -> Commands {
    [Input {
        x: 0,
        z: 0,
        button: Button::Use,
    }; 4]
}

#[test]
fn replay_equality_tracks_the_native_digest_before_and_after_movement() {
    let mut a = Game::new(mission()).unwrap();
    let mut b = Game::new(mission()).unwrap();
    let check = |a: &Game, b: &Game, equal| {
        assert_eq!(a.same_replay_state(b), equal);
        assert_eq!(a.digest() == b.digest(), equal);
    };
    check(&a, &b, true);
    for _ in 0..12 {
        let input = a.scripted();
        a.step(input).unwrap();
        check(&a, &b, false);
        b.step(input).unwrap();
        check(&a, &b, true);
    }
    b.wildlife.advance().unwrap();
    assert_eq!(a.state(), b.state());
    check(&a, &b, false);
}

#[test]
fn one_shared_expedition() {
    let mut g = Game::new(mission()).unwrap();
    let mut receipts = vec![];
    let mut awards = vec![];
    let mut blocked = 0;
    let mut live = Vec::new();
    while !g.finished() {
        let inputs = g.scripted();
        let e = g.step(inputs).unwrap();
        live.push(inputs);
        blocked += e.blocked.iter().flatten().count();
        if let Some(c) = e.combat {
            awards.extend(c.rewards);
        }
        for a in e.actions {
            if a.effect.advances() && a.effect != Effect::AlreadyDone {
                receipts.push(a.effect);
            }
        }
    }
    let p = &g.state.progress;
    assert_eq!(
        (p.gear, p.fire, p.entered, p.defeat, p.returned, p.delivered),
        (
            Some(377),
            Some(465),
            Some(900),
            Some(3151),
            Some(3251),
            Some(3517)
        )
    );
    assert_eq!(g.state.stage, Stage::Won);
    assert_eq!(blocked, 0);
    for effect in [
        Effect::Entered,
        Effect::Built,
        Effect::Forged,
        Effect::Delivered,
    ] {
        assert_eq!(receipts.iter().filter(|v| **v == effect).count(), 1);
    }
    assert_eq!(
        awards.iter().map(|e| (e.slot, e.count)).collect::<Vec<_>>(),
        [(0, 1), (1, 1), (2, 1), (3, 1)]
    );
    assert_eq!(
        g.state.camp,
        Camp {
            gear: true,
            fire: true,
            berries: 2,
            delivered: true,
            ..Camp::default()
        }
    );
    assert_eq!(
        (
            g.wildlife.tick(),
            g.wildlife.counts().crossings,
            g.wildlife.counts().wakes
        ),
        (1167, 12, 3)
    );
    assert_eq!(
        g.trace(),
        "886af01e9d3041c658ac0a953f2fd1eceff8546f69287eaae87d4ff2d7efd457"
    );
    assert_eq!(
        g.digest(),
        "576521525ace057fd266f73a4431007771cb6953e6469c7862e1d5d2bd47b84b"
    );
    let done = g.report();
    assert_eq!(g.step(use_all()), Err("expedition_ended"));
    assert_eq!(g.report(), done);
    let mut copy = Game::new(mission()).unwrap();
    for inputs in live {
        copy.step(inputs).unwrap();
    }
    assert_eq!(copy.report(), done);
}

#[test]
fn rules_one_still_replays_the_original_expedition() {
    let mut legacy = mission();
    legacy.rules = 1;
    let mut g = Game::new(legacy).unwrap();
    complete(&mut g);
    assert_eq!(g.state.progress.delivered, Some(3790));
    assert_eq!(
        g.trace(),
        "055c983e4209a61c9b3e0b2acebaae388f181b4419a54a46dd520f6e83e6e86a"
    );
    assert_eq!(
        g.digest(),
        "b170dabdd83dba5dabec5f2d99f9b6b3f3ac0648b6d8e99c27f4d934d5cfcfa0"
    );
}

#[test]
fn four_visitors_cannot_copy_a_resource_or_pay_twice() {
    let mut m = mission();
    m.spawn = [m.land.sites[0].at; 4];
    m.routes = [const { Vec::new() }; 4];
    let mut g = Game::new(m).unwrap();
    let events = g.step(use_all()).unwrap();
    assert_eq!(
        events.actions.iter().map(|e| e.effect).collect::<Vec<_>>(),
        [
            Effect::Gathered,
            Effect::Regrowing,
            Effect::Regrowing,
            Effect::Regrowing
        ]
    );
    assert_eq!(g.state.camp.timber, 2);
    g.advance_to(REPLENISH - 1).unwrap();
    g.step(use_all()).unwrap();
    assert_eq!(g.state.camp.timber, 2);
    g.step(use_all()).unwrap();
    assert_eq!(g.state.camp.timber, 4);
    let mut m = mission();
    m.spawn = [m.land.landmark(Kind::Hearth); 4];
    let mut g = Game::new(m).unwrap();
    g.state.camp.timber = 5;
    g.state.camp.stone = 1;
    let old = g.state.camp;
    assert!(
        g.step(use_all())
            .unwrap()
            .actions
            .iter()
            .all(|r| r.effect == Effect::Shortage)
    );
    assert_eq!(g.state.camp, old);
    g.state.camp.stone = 5;
    let e = g.step(use_all()).unwrap();
    assert_eq!(e.actions[0].effect, Effect::Built);
    assert!(
        e.actions[1..]
            .iter()
            .all(|r| r.effect == Effect::AlreadyDone)
    );
    assert_eq!((g.state.camp.timber, g.state.camp.stone), (3, 3));
}

#[test]
fn can_freeze_eat_and_warm_up_and_a_fight_suspends_the_valley() {
    let mut m = mission();
    m.chill_ticks = 15;
    m.routes = [const { Vec::new() }; 4];
    m.spawn = [m.land.landmark(Kind::Hearth); 4];
    let mut cold = Game::new(m.clone()).unwrap();
    complete(&mut cold);
    assert_eq!((cold.state.stage, cold.state.tick), (Stage::Frozen, 1500));
    assert_eq!(cold.state.progress.frozen, Some(1499));
    let mut g = Game::new(m).unwrap();
    g.advance_to(900).unwrap();
    g.state.camp.berries = 1;
    let eat = Input {
        button: Button::Eat,
        ..Default::default()
    };
    let e = g.step([eat; 4]).unwrap();
    assert_eq!(e.actions[0].effect, Effect::Ate);
    assert_eq!(e.actions[1].effect, Effect::NoFood);
    assert_eq!(g.state.team.map(|p| p.warmth), [75, 40, 40, 40]);
    g.state.camp.fire = true;
    g.advance_to(1800).unwrap();
    assert_eq!(g.state.team.map(|p| p.warmth), [100; 4]);
    let mut g = Game::new(mission()).unwrap();
    g.advance_to(901).unwrap();
    let before = (g.wildlife.digest(), g.state.team);
    g.advance_to(3252).unwrap();
    assert_eq!(before, (g.wildlife.digest(), g.state.team));
    assert_eq!(g.state.stage, Stage::Return);
    assert!(g.state.camp.seal);
}

#[test]
fn sweep_hits_a_rock_moves_along_its_edge_and_rejects_bad_controls_atomically() {
    let mut m = mission();
    m.spawn[0] = [-6, 15];
    let mut g = Game::new(m).unwrap();
    let mut orders = [Input::default(); 4];
    orders[0].x = 1;
    for _ in 0..8 {
        g.step(orders).unwrap();
    }
    let x = g.state.team[0].at[0];
    assert!(x > -6 * M && x < -5 * M);
    orders[0].z = 1;
    let e = g.step(orders).unwrap();
    assert_eq!(e.blocked[0], Some(1));
    assert_eq!(x, g.state.team[0].at[0]);
    assert!(g.state.team[0].at[1] > 15 * M);
    let before = g.report();
    orders[3].z = 2;
    assert_eq!(g.step(orders), Err("invalid_control"));
    assert_eq!(before, g.report());
}

#[test]
fn signed_edges_and_navigation_bounds() {
    let mut m = mission();
    m.land.radius = 4096;
    m.spawn[0] = [-262144, 262207];
    assert!(matches!(Game::new(m.clone()), Err("navigation_budget")));
    m.routes[0].clear();
    let mut g = Game::new(m).unwrap();
    let start = g.state.team[0].at;
    for _ in 0..16 {
        g.step(
            [Input {
                x: -1,
                z: 1,
                button: Button::Wait,
            }; 4],
        )
        .unwrap();
    }
    assert_eq!(g.state.team[0].at, [start[0], start[1] + M - 1]);
    let a = g.mission.land.surface([-262144, 262208]);
    assert!((-55..=3850).contains(&a.height_cm));
    assert_eq!(dist2([i32::MIN; 2], [i32::MAX; 2]), i64::MAX);
}

#[test]
fn reject_ambiguous_maps_and_schedules() {
    let mut m = mission();
    m.land.sites[0].id = m.land.sites[1].id.clone();
    assert!(matches!(Game::new(m), Err("invalid_site")));
    let mut m = mission();
    m.land.props[0].at = m.land.landmark(Kind::Den);
    assert!(matches!(Game::new(m), Err("invalid_prop")));
    let mut m = mission();
    m.ticks = 36000;
    m.land.herd = 16;
    assert!(matches!(Game::new(m), Err("work_limit")));
    let mut m = mission();
    let span = Span {
        slot: 0,
        tick: 1,
        ticks: 10,
        input: Input::default(),
    };
    m.controls = vec![span, span];
    assert!(matches!(Game::new(m), Err("invalid_control")));
    assert!(matches!(
        Mission::read(&vec![0; MAX_BYTES + 1]),
        Err("input_limit")
    ));
    let mut m = mission();
    m.weapons.light.path.clear();
    assert!(matches!(Game::new(m), Err("invalid_weapon")));
}

#[test]
fn compact_controller_symbols_cover_all_commands() {
    let mut used = std::collections::BTreeSet::new();
    for x in -1..=1 {
        for z in -1..=1 {
            for button in [
                Button::Wait,
                Button::Use,
                Button::Eat,
                Button::Light,
                Button::Heavy,
                Button::Dodge,
                Button::Jump,
            ] {
                let input = Input { x, z, button };
                let code = input.code().unwrap();
                assert!(used.insert(code));
                assert_eq!(Input::unpack(code).unwrap(), input);
            }
        }
    }
    assert_eq!(used.len(), 63);
    for n in 63..=u8::MAX {
        assert_eq!(Input::unpack(n), Err("invalid_control"));
    }
}

#[test]
fn save_replays_actual_seat_inputs_and_validates_each_boundary() {
    let mut log = Journal::new(mission()).unwrap();
    let mut hits = 0;
    let mut resumed = None;
    while !log.game().finished() {
        let t = log.game().state().tick;
        if [0, 167, 465, 901, 1263, 3500].contains(&t) {
            let bytes = serde_json::to_vec(&log.save()).unwrap();
            let copy = Save::read(&bytes).unwrap().verify().unwrap();
            assert_eq!(copy.save(), log.save());
            resumed = Some(copy);
        }
        let mut cmd = log.game().scripted();
        if t == 25 {
            cmd[1] = Input::default();
        }
        let (events, contacts) = log.inspect(cmd).unwrap();
        hits += contacts.len();
        if let Some(s) = &mut resumed {
            assert_eq!(s.step(cmd).unwrap(), events);
        }
    }
    assert!(hits > 0);
    assert_eq!(resumed.unwrap().save(), log.save());
    let final_save = log.save();
    assert_eq!(final_save.verify().unwrap().save(), final_save);
    let mut s = final_save.clone();
    s.mission.land.seed += 1;
    assert!(matches!(s.verify(), Err("mission_changed")));
    let mut s = final_save.clone();
    s.trace.clear();
    assert!(matches!(s.verify(), Err("replay_diverged")));
    let mut s = final_save.clone();
    s.lanes[0].replace_range(0..1, "#");
    assert!(matches!(s.verify(), Err("invalid_lanes")));
    let mut s = final_save;
    s.lanes[3].pop();
    assert!(matches!(s.verify(), Err("invalid_lanes")));
}

#[test]
fn an_unfunded_hearth_shows_the_shortfall_before_freezing() {
    let mut m = mission();
    m.costs.fire[0] = 5;
    let mut g = Game::new(m).unwrap();
    g.advance_to(915).unwrap();
    let v = g.report();
    assert_eq!(v["remaining"]["next"], "build_hearth");
    assert_eq!(v["remaining"]["missing"]["timber"], 3);
    assert_eq!(v["remaining"]["missing"]["stone"], 0);
    complete(&mut g);
    assert_eq!(g.state.stage, Stage::Frozen);
    assert_eq!(g.state.progress.frozen, Some(4799));
    assert_eq!(g.state.progress.entered, None);
}

#[test]
fn valley_and_battle_timing_are_editable_without_changing_the_rules() {
    let mut m = mission();
    m.boss.moves[0].windup = 84;
    let mut g = Game::new(m.clone()).unwrap();
    complete(&mut g);
    assert_eq!(g.state.progress.delivered, Some(3510));
    m.land.sites[0].at = [2, 17];
    m.land.props[1].at = [-3, 14];
    m.land.river_z = 9;
    m.land.hills[2].rise_cm = 1845;
    let mut g = Game::new(m).unwrap();
    complete(&mut g);
    assert_eq!(g.state.progress.delivered, Some(3993));
    assert_eq!(g.state.stage, Stage::Won);
}

#[test]
fn checkpoints_restore_the_selected_move_across_both_guardian_shifts() {
    let mut m = mission();
    m.rules = 3;
    m.boss.phases = Some(
        serde_json::from_value(serde_json::json!({
            "opening":[0,1], "shifts":[{"at_hp":1800,"cycle":[2,0,1]},{"at_hp":800,"cycle":[1,2,1]}]
        }))
        .unwrap(),
    );
    let mut log = Journal::new(m).unwrap();
    let mut phases = Vec::new();
    let mut legacy = Sha256::new_with_prefix(b"taktvale-frontier-input-events-1");
    let mut resumed: Option<Journal> = None;
    while !log.game().finished() {
        let before = log.game().hunt().state().boss.rotation;
        let input = log.game().scripted();
        let tick = log.game().state().tick;
        let events = log.step(input).unwrap();
        let row = serde_json::to_vec(&(tick, input, &events)).unwrap();
        assert_eq!(log.game().history_row, row);
        legacy.update(row);
        if let Some(other) = &mut resumed {
            assert_eq!(other.step(input).unwrap(), events);
            assert_eq!(other.game().hunt().state(), log.game().hunt().state());
        }
        let boss = log.game().hunt().state().boss;
        if let Some(chosen) = boss.rotation
            && before.map(|r| r.phase) != Some(chosen.phase)
        {
            phases.push((chosen.phase, boss.cast.unwrap().index));
            let bytes = serde_json::to_vec(&log.save()).unwrap();
            let copy = Save::read(&bytes).unwrap().verify().unwrap();
            assert_eq!(copy.save(), log.save());
            assert_eq!(copy.game().hunt().state().boss, boss);
            resumed = Some(copy);
        }
    }
    assert_eq!(log.game().trace(), format!("{:x}", legacy.finalize()));
    assert_eq!(phases, vec![(0, 0), (1, 2), (2, 1)]);
    assert_eq!(log.game().state.stage, Stage::Won);
    assert_eq!(resumed.unwrap().save(), log.save());
    let mut altered = log.save();
    altered.mission.boss.phases.as_mut().unwrap().shifts[0]
        .cycle
        .swap(0, 1);
    assert!(matches!(altered.verify(), Err("mission_changed")));
}
