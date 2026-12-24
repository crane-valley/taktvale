use super::{super::SAMPLE, *};

fn mission() -> Mission {
    Mission::read(SAMPLE.as_bytes()).unwrap()
}

fn cue(stage: CueStage, offset: u32, slot: u8, ticks: u32, input: Input) -> Cue {
    Cue {
        stage,
        offset,
        slot,
        ticks,
        input,
    }
}

fn sheet(cues: Vec<Cue>) -> Sheet {
    Sheet { version: 1, cues }
}

#[test]
fn reads_only_bounded_named_cues() {
    let valid = br#"{"version":1,"cues":[{"stage":"encounter","offset":0,"slot":2,"ticks":1,"input":{"x":0,"z":0,"button":"wait"}}]}"#;
    assert_eq!(
        Sheet::read(valid).unwrap().cues[0],
        cue(CueStage::Encounter, 0, 2, 1, Input::default())
    );
    for invalid in [
        &br#"[1,[]]"#[..],
        br#"{"version":1,"cues":[["encounter",0,2,1,[0,0,"wait"]]]}"#,
        br#"{"version":1,"cues":[{"stage":"explore","offset":0,"slot":2,"ticks":1,"input":{"x":0,"z":0,"button":"wait"}}]}"#,
        br#"{"version":1,"cues":[],"extra":true}"#,
    ] {
        assert_eq!(Sheet::read(invalid).unwrap_err(), "invalid_cue_sheet");
    }
    assert_eq!(
        Sheet::read(&vec![b' '; MAX_BYTES + 1]).unwrap_err(),
        "input_limit"
    );
    assert_eq!(
        Sheet::read(br#"{"version":0,"cues":[]}"#).unwrap_err(),
        "cue_sheet_version"
    );
    assert_eq!(
        compose(
            mission(),
            &sheet(vec![cue(CueStage::Return, 0, 4, 1, Input::default())])
        )
        .unwrap_err()
        .code,
        "invalid_cue"
    );
    assert_eq!(
        compose(
            mission(),
            &sheet(vec![cue(
                CueStage::Return,
                u32::MAX,
                0,
                1,
                Input::default()
            )])
        )
        .unwrap_err()
        .code,
        "cue_budget"
    );
}

#[test]
fn uses_first_input_tick_and_keeps_resolved_cues_in_input_order() {
    let mut original = Journal::new(mission()).unwrap();
    while !original.game().finished() {
        original.step(original.game().scripted()).unwrap();
    }
    let progress = &original.game().state().progress;
    let encounter = progress.entered.unwrap() + 1;
    let returning = progress.returned.unwrap() + 1;
    let last_fight_tick = returning - 1;
    let before = original.save();
    let last_command = before.at(last_fight_tick).unwrap()[2];
    let first_return_command = before.at(returning).unwrap()[1];
    let first_encounter_command = before.at(encounter).unwrap()[0];

    let mid = compose(
        mission(),
        &sheet(vec![
            cue(CueStage::Return, 0, 1, 1, first_return_command),
            cue(CueStage::Encounter, 0, 0, 1, first_encounter_command),
            cue(
                CueStage::Encounter,
                last_fight_tick - encounter,
                2,
                1,
                last_command,
            ),
        ]),
    )
    .unwrap();
    assert_eq!(mid.progress, *progress);
    assert_eq!(mid.stage, Stage::Won);
    assert_eq!(
        (
            mid.resolved[0].cue,
            mid.resolved[0].anchor,
            mid.resolved[0].tick
        ),
        (0, returning, returning)
    );
    assert_eq!(
        (
            mid.resolved[1].cue,
            mid.resolved[1].anchor,
            mid.resolved[1].tick
        ),
        (1, encounter, encounter)
    );
    assert_eq!(mid.resolved[2].tick + mid.resolved[2].ticks, returning);
    assert_ne!(before.source, mid.save.source);
    assert_eq!(
        (&mid.save.trace, &mid.save.state, &mid.save.lanes),
        (&before.trace, &before.state, &before.lanes)
    );
    Save::read(&serde_json::to_vec(&mid.save).unwrap())
        .unwrap()
        .verify()
        .unwrap();

    let problem = compose(
        mission(),
        &sheet(vec![cue(
            CueStage::Encounter,
            last_fight_tick - encounter,
            2,
            2,
            last_command,
        )]),
    )
    .unwrap_err();
    assert_eq!(problem.code, "cue_crosses_stage");
    assert_eq!(problem.tick, Some(returning));
    assert_eq!(problem.stage, Some(Stage::Return));
}

#[test]
fn rejects_conflicting_or_unreachable_cues_but_allows_incomplete_runs() {
    let mut short = mission();
    short.ticks = 905;
    let start = 901;
    let first = cue(CueStage::Encounter, 0, 2, 1, Input::default());
    let not_won = compose(short.clone(), &sheet(vec![first])).unwrap();
    assert_eq!(not_won.stage, Stage::Encounter);
    assert_eq!(not_won.save.tick, short.ticks);
    assert_eq!(not_won.resolved[0].tick, start);

    let problem = compose(short.clone(), &sheet(vec![first, first])).unwrap_err();
    assert_eq!(problem.code, "cue_overlap");
    assert_eq!(
        (problem.cue, problem.conflicting_cue, problem.tick),
        (Some(1), Some(0), Some(start))
    );

    let mut fixed = short.clone();
    fixed.controls.push(Span {
        slot: 2,
        tick: start,
        ticks: 1,
        input: Input::default(),
    });
    let problem = compose(fixed, &sheet(vec![first])).unwrap_err();
    assert_eq!(problem.code, "cue_overlaps_control");
    assert_eq!(problem.tick, Some(start));

    let late = Cue { offset: 4, ..first };
    let problem = compose(short.clone(), &sheet(vec![late])).unwrap_err();
    assert_eq!(problem.code, "cue_budget");
    assert_eq!(problem.tick, Some(short.ticks));

    short.ticks = 100;
    let problem = compose(short, &sheet(vec![first])).unwrap_err();
    assert_eq!(problem.code, "cue_unreached");
    assert_eq!(problem.boundary, Some(100));
    assert_eq!(problem.stage, Some(Stage::Explore));
}

#[test]
fn compiled_replay_observes_the_same_inputs_and_events_as_the_saved_guide() {
    let brief = example().unwrap();
    let record = |seen: &mut Vec<_>, game: &Game, events: &Events| {
        seen.push((game.state().tick, game.state().stage, events.clone()));
    };
    let (guide, seen) = compose_with(brief.mission, &brief.sheet, Vec::new(), record).unwrap();
    let (verified, expected) = guide.save.verify_with(Vec::new(), record).unwrap();
    assert_eq!(seen.len(), guide.save.tick as usize);
    assert_eq!(seen, expected);
    assert_eq!(verified.save(), guide.save);
    assert_eq!(verified.game().state().stage, guide.stage);
}

#[test]
fn moves_the_same_fight_with_the_den_and_observes_real_outcomes() {
    let Brief { mut mission, sheet } = example().unwrap();
    let original = compose(mission.clone(), &sheet).unwrap();
    let den = mission
        .land
        .sites
        .iter_mut()
        .find(|s| s.id == "crater")
        .unwrap();
    den.at[0] += 6;
    let moved = compose(mission, &sheet).unwrap();
    for (guide, anchor) in [(&original, 901), (&moved, 949)] {
        assert_eq!(guide.stage, Stage::Won);
        let cues = &guide.resolved;
        assert_eq!(guide.progress.entered, Some(anchor - 1));
        assert_eq!(cues[0].first_start, Some(anchor + 38));
        let impact = cues[0].first_hit.unwrap();
        assert_eq!((impact.swing_tick, impact.tick), (anchor + 38, anchor + 63));
        assert_eq!((impact.zone, impact.damage), (hunt::Zone::Crown, 42));
        assert_eq!(cues[1].first_start, Some(anchor + 49));
        assert_eq!(cues[2].first_start, Some(anchor + 60));
        assert_eq!(cues[3].anchor, guide.progress.returned.unwrap() + 1);
        assert_eq!(cues[3].first_start, None);
        let guide_bytes = serde_json::to_vec(&guide.save.mission).unwrap();
        assert_eq!(Mission::read(&guide_bytes).unwrap(), guide.save.mission);
        let verified = guide.save.verify().unwrap();
        assert!(verified.game().state().camp.delivered);
        assert_eq!(
            verified.game().hunt().state().members.map(|m| m.rewards),
            [1; 4]
        );
    }
    assert_ne!(original.save.source, moved.save.source);
    assert_ne!(original.save.trace, moved.save.trace);
}

#[test]
fn ignored_requests_do_not_claim_starts_or_another_swings_damage() {
    let Brief {
        mut mission,
        mut sheet,
    } = example().unwrap();
    mission.ticks = 1000;
    sheet.cues.truncate(1);
    sheet.cues.push(cue(
        CueStage::Encounter,
        39,
        0,
        3,
        Input {
            button: Button::Light,
            ..Input::default()
        },
    ));
    sheet.cues.push(cue(
        CueStage::Encounter,
        62,
        0,
        1,
        Input {
            button: Button::Dodge,
            ..Input::default()
        },
    ));
    let run = compose(mission.clone(), &sheet).unwrap();
    assert!(run.resolved[0].first_hit.is_some());
    for entry in &run.resolved[1..] {
        assert_eq!((entry.first_start, entry.first_hit), (None, None));
    }
    for (stage, button) in [
        (CueStage::Encounter, Button::Use),
        (CueStage::Return, Button::Heavy),
    ] {
        sheet.cues[0].stage = stage;
        sheet.cues[0].input.button = button;
        let problem = compose(mission.clone(), &sheet).unwrap_err();
        assert_eq!((problem.code, problem.cue), ("cue_button", Some(0)));
    }
}

#[test]
fn accepts_an_attack_even_if_the_same_tick_knocks_the_attacker_down() {
    let mut m = mission();
    m.ticks = 905;
    m.boss.approach = 1;
    m.boss.moves[0] = hunt::Move {
        kind: hunt::Pattern::Crash,
        windup: 1,
        active: 2,
        recovery: 30,
        reach: 40_000,
        radius: 3_000,
        damage: 100,
    };
    let mut cues: Vec<_> = (0..4)
        .map(|slot| cue(CueStage::Encounter, 0, slot, 3, Input::default()))
        .collect();
    cues.push(cue(
        CueStage::Encounter,
        3,
        0,
        1,
        Input {
            button: Button::Heavy,
            ..Input::default()
        },
    ));
    let run = compose(m, &sheet(cues)).unwrap();
    let journal = run.save.verify().unwrap();
    let player = journal.game().hunt().state().members[0];
    assert_eq!(player.hp, 0);
    assert_eq!(player.stamina, 100 - run.save.mission.weapons.heavy.cost);
    assert!(player.swing.is_none());
    assert_eq!(run.resolved[4].first_hit, None);
    assert_eq!(run.resolved[4].first_start, Some(904));
}
