use serde_json::{Value, json};
use taktvale_expedition::frontier::{
    Game, Journal, Mission, SAMPLE, Save, Stage,
    world::{Clock, MAX_WORLD_SAVE, WorldJournal, WorldSave},
};
use taktvale_space::{
    LIMIT, LocalPosition, LocalTick, METRE, Position, REGION, TickSpan, WorldAnchor, WorldTick,
};

fn journal() -> Journal {
    Journal::new(Mission::read(SAMPLE.as_bytes()).unwrap()).unwrap()
}

fn anchor(position: [i64; 3]) -> WorldAnchor {
    WorldAnchor::new(Position::new(position).unwrap())
}

fn restored(bytes: &[u8]) -> WorldJournal {
    WorldSave::read(bytes).unwrap().verify().unwrap()
}

#[test]
fn repeated_save_round_trips_recover_every_consumed_input_and_clock() {
    check_journey(1, 3525, 3791);
    check_journey(2, 3252, 3518);
}

fn check_journey(rules: u8, home: u32, finish: u32) {
    let first = (1_u64 << 53) - 2;
    let origin = [
        -LIMIT + 10_000 * REGION - 1,
        -17,
        LIMIT - 10_000 * REGION + 1,
    ];
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.rules = rules;
    let mut reference = Journal::new(mission.clone()).unwrap();
    let mut world = WorldJournal::new(
        Journal::new(mission).unwrap(),
        anchor(origin),
        WorldTick(first),
    )
    .unwrap();
    let mut history = Vec::new();
    loop {
        let game = reference.game();
        let tick = game.state().tick;
        if [0, 1, 900, 901, 902, 1801, home - 1, home, home + 1, finish].contains(&tick) {
            let bytes = serde_json::to_vec(&world.save().unwrap()).unwrap();
            world = restored(&bytes);
            let saved = world.save().unwrap();
            assert_eq!(serde_json::to_vec(&saved).unwrap(), bytes);
            assert_eq!(saved.expedition(), &reference.save());
            assert_eq!(world.anchor().origin().world(), origin);
            assert_eq!(world.first_tick(), WorldTick(first));
            assert_eq!(world.world_tick(), WorldTick(first + u64::from(tick)));
            let mut seen = Vec::new();
            for interval in world.intervals().unwrap() {
                let span = interval.span;
                assert_eq!(span.local_tick(span.end_world()), None);
                for t in span.first_world().0..span.end_world().0 {
                    assert_eq!(t, first + seen.len() as u64);
                    let local = span.local_tick(WorldTick(t)).unwrap();
                    assert_eq!(span.world_tick(local), Some(WorldTick(t)));
                    seen.push((interval.clock, local));
                }
            }
            assert_eq!(seen, history);
        }
        let positions = world.valley_positions().unwrap();
        for (player, position) in game.state().team.iter().zip(positions) {
            let [x, z] = player.at.map(i64::from);
            let cm = i64::from(game.mission().land.elevation(player.at));
            let y = (cm * METRE + cm.signum() * 50) / 100;
            assert_eq!(
                position.world(),
                [origin[0] + x, origin[1] + y, origin[2] + z]
            );
        }
        if game.finished() {
            assert_eq!(tick, finish);
            assert_eq!(game.state().stage, Stage::Won);
            assert_eq!(world.step(Default::default()), Err("expedition_ended"));
            assert_eq!(world.save().unwrap().expedition(), &reference.save());
            if rules == 1 {
                let original = Position::from_parts(
                    [-2_000_000_000, 0, 2_000_000_000],
                    [REGION as u32 - 1, 0, 1],
                )
                .unwrap();
                let old =
                    WorldJournal::new(reference, WorldAnchor::new(original), WorldTick(first))
                        .unwrap();
                assert_eq!(
                    json!(old.save().unwrap())["digest"],
                    "47843cf72900661bda413b96d859cc73dbdbc02d43491fe767824f2e1a6ae4bb"
                );
            }
            break;
        }
        let wild = game.wildlife().tick();
        let fight = game.hunt().state().tick;
        let inputs = game.scripted();
        let events = reference.step(inputs).unwrap();
        history.push(if events.combat.is_some() {
            (Clock::Encounter, LocalTick(fight))
        } else {
            (Clock::Wildlife, LocalTick(wild))
        });
        assert_eq!(world.step(inputs).unwrap(), events);
        assert_eq!(world.game().state(), reference.game().state());
        assert_eq!(world.game().hunt().state(), reference.game().hunt().state());
        assert_eq!(
            world.game().wildlife().tick(),
            reference.game().wildlife().tick()
        );
    }
}

#[test]
fn explicit_placement_keeps_live_commands_and_never_guesses_an_origin() {
    let mut live = journal();
    for _ in 0..11 {
        live.step(Default::default()).unwrap();
    }
    while live.game().state().stage != Stage::Encounter {
        live.step(live.game().scripted()).unwrap();
    }
    let entry = live.game().state().tick;
    assert_ne!(entry, 901);
    live.step(live.game().scripted()).unwrap();
    let legacy = live.save();
    let bytes = serde_json::to_vec(&legacy).unwrap();
    assert!(WorldSave::read(&bytes).is_err());
    assert!(WorldJournal::place(&bytes).is_err());
    let place = |x: i32| {
        let request = json!({
            "anchor":{"region":[x,0,-1],"local":[0,0,1]},
            "first_tick":"1000", "expedition":legacy
        });
        let placed = WorldJournal::place(&serde_json::to_vec(&request).unwrap()).unwrap();
        let save = placed.save().unwrap();
        assert_eq!(serde_json::to_vec(save.expedition()).unwrap(), bytes);
        let envelope = serde_json::to_vec(&save).unwrap();
        assert!(Save::read(&envelope).is_err());
        let recovered = restored(&envelope);
        let spans = recovered.intervals().unwrap();
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].span.local_inputs(), LocalTick(0)..LocalTick(entry));
        assert_eq!(
            spans[1].span.first_world(),
            WorldTick(1000 + u64::from(entry))
        );
        assert_eq!(recovered.game().digest(), live.game().digest());
        assert_eq!(recovered.game().trace(), live.game().trace());
        json!(save)
    };
    assert_ne!(
        place(-2_000_000_000)["digest"],
        place(2_000_000_000)["digest"]
    );
}

#[test]
fn world_exhaustion_cannot_consume_an_input_even_after_recovery() {
    let mut world = WorldJournal::new(journal(), anchor([0; 3]), WorldTick(u64::MAX - 1)).unwrap();
    world.step(Default::default()).unwrap();
    let saved = world.save().unwrap();
    let mut world = restored(&serde_json::to_vec(&saved).unwrap());
    assert_eq!(world.world_tick(), WorldTick(u64::MAX));
    assert_eq!(world.step(Default::default()), Err("world_tick_overflow"));
    assert_eq!(world.save().unwrap(), saved);
    let log = saved.expedition().verify().unwrap();
    assert_eq!(
        WorldJournal::new(log, anchor([0; 3]), WorldTick(u64::MAX)).err(),
        Some("world_tick_overflow")
    );
}

#[test]
fn an_interrupted_expedition_recovers_the_same_freeze_or_budget_stop() {
    use taktvale_expedition::frontier::Kind;

    for (chill, budget, end, stage) in [
        (15, 7200, 1500, Stage::Frozen),
        (600, 40, 40, Stage::Explore),
    ] {
        let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
        mission.land.radius = 4096;
        mission.land.herd = 1;
        mission.spawn = [mission.land.landmark(Kind::Hearth); 4];
        mission.chill_ticks = chill;
        mission.routes = Default::default();
        mission.ticks = budget;
        let mut log = Journal::new(mission).unwrap();
        while log.game().state().tick < end - 1 {
            log.step(log.game().scripted()).unwrap();
        }
        let first = WorldTick(u64::MAX - u64::from(end));
        let origin = anchor([-LIMIT + 4096 * REGION, 0, LIMIT - 4097 * REGION]);
        let initial = WorldJournal::new(log, origin, first).unwrap();
        let prefix = initial.save().unwrap();
        let mut world = restored(&serde_json::to_vec(&prefix).unwrap());
        let mut local = prefix.expedition().verify().unwrap();
        assert_eq!(
            world.step(world.game().scripted()).unwrap(),
            local.step(local.game().scripted()).unwrap()
        );
        assert_eq!(world.world_tick(), WorldTick(u64::MAX));
        assert!(world.game().finished());
        assert_eq!(world.game().state().stage, stage);
        let save = world.save().unwrap();
        assert_eq!(save.expedition(), &local.save());
        let mut terminal = restored(&serde_json::to_vec(&save).unwrap());
        assert_eq!(terminal.step(Default::default()), Err("expedition_ended"));
        assert_eq!(terminal.save().unwrap(), save);
    }
}

#[test]
fn placement_reserves_unvisited_tiles_and_extreme_heights_on_every_axis() {
    let r = i64::from(journal().game().mission().land.radius);
    let lo = -LIMIT + r * REGION;
    let hi = LIMIT - (r + 1) * REGION;
    for (point, sign) in [
        ([lo, -LIMIT + 2253, lo], -1),
        ([hi, LIMIT - 1 - 157696, hi], 1),
    ] {
        let world = WorldJournal::new(journal(), anchor(point), WorldTick(0)).unwrap();
        assert!(world.valley_positions().is_ok());
        for axis in 0..3 {
            let mut outside = point;
            outside[axis] += sign;
            assert_eq!(
                WorldJournal::new(journal(), anchor(outside), WorldTick(0)).err(),
                Some("world_bounds")
            );
        }
    }
}

#[test]
fn noncanonical_corrupt_and_oversized_envelopes_are_refused() {
    let mut world = WorldJournal::new(journal(), anchor([0; 3]), WorldTick(0)).unwrap();
    world.step(Default::default()).unwrap();
    let clean = json!(world.save().unwrap());
    let read = |value: &Value| WorldSave::read(&serde_json::to_vec(value).unwrap()).err();
    for (pointer, invalid, code) in [
        ("/first_tick", json!("00"), "invalid_world_tick"),
        ("/world_tick", json!(1), "invalid_world_save"),
        (
            "/world_tick",
            json!("18446744073709551616"),
            "invalid_world_tick",
        ),
        ("/world_tick", json!("2"), "clock_mismatch"),
        ("/spans/0/first_world", json!("+0"), "invalid_world_tick"),
        ("/spans/0/clock", json!("other"), "invalid_world_save"),
        (
            "/anchor",
            json!([[0, 0, 0], [0, 0, 0]]),
            "invalid_world_save",
        ),
        ("/anchor/local/1", json!(REGION), "invalid_anchor"),
        ("/anchor/region/2", json!(1), "world_save_digest"),
        ("/expedition/lanes/0", json!("5"), "world_save_digest"),
        ("/version", json!(2), "world_save_version"),
    ] {
        let mut changed = clean.clone();
        *changed.pointer_mut(pointer).unwrap() = invalid;
        assert_eq!(read(&changed), Some(code), "{pointer}");
    }
    let mut extra = clean.clone();
    extra["anchor"]["extra"] = json!(true);
    assert_eq!(read(&extra), Some("invalid_world_save"));
    let duplicate = clean.to_string().replacen('{', r#"{"version":1,"#, 1);
    assert_eq!(
        WorldSave::read(duplicate.as_bytes()).err(),
        Some("invalid_world_save")
    );
    let mut padded = serde_json::to_vec(&clean).unwrap();
    padded.resize(MAX_WORLD_SAVE, b' ');
    assert!(WorldSave::read(&padded).is_ok());
    padded.push(b' ');
    assert_eq!(WorldSave::read(&padded).err(), Some("input_limit"));
    assert_eq!(WorldJournal::place(&padded).err(), Some("input_limit"));
}

#[test]
fn emberford_resumes_after_combat_and_recovery_without_advancing_wildlife() {
    check_hunt_clock(1, 3524);
    check_hunt_clock(2, 3251);
}

fn check_hunt_clock(rules: u8, returned: u32) {
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.rules = rules;
    let mut reference = Game::new(mission.clone()).unwrap();
    let mut journal = Journal::new(mission).unwrap();
    let first = (1_u64 << 32) - 1801;
    let duration = returned - 900;
    let travel = TickSpan::new(WorldTick(first), LocalTick(0)..LocalTick(901)).unwrap();
    let fight = TickSpan::new(travel.end_world(), LocalTick(0)..LocalTick(duration)).unwrap();
    let home = travel
        .resume_at(
            fight.end_world(),
            LocalTick(reference.mission().ticks - duration),
        )
        .unwrap();
    let anchor = anchor([-LIMIT + 2 * REGION, 0, LIMIT - 2 * REGION]);
    while !reference.finished() {
        let tick = reference.state().tick;
        if [900, 901, 1801, returned, returned + 1].contains(&tick) {
            let bytes = serde_json::to_vec(&journal.save()).unwrap();
            journal = Save::read(&bytes).unwrap().verify().unwrap();
            assert_eq!(journal.game().trace(), reference.trace());
            assert_eq!(journal.game().digest(), reference.digest());
        }
        let game = journal.game();
        let world = WorldTick(first + u64::from(tick));
        let wild = LocalTick(game.wildlife().tick());
        let combat = LocalTick(game.hunt().state().tick);
        let exploring = travel.local_tick(world).or_else(|| home.local_tick(world));
        if game.state().stage == Stage::Encounter {
            assert_eq!(exploring, None);
            assert_eq!(fight.local_tick(world), Some(combat));
            assert_eq!(fight.world_tick(combat), Some(world));
        } else {
            assert_eq!(fight.local_tick(world), None);
            assert_eq!(exploring, Some(wild));
            assert_eq!(
                travel.world_tick(wild).or_else(|| home.world_tick(wild)),
                Some(world)
            );
        }
        for player in game.state().team {
            let [x, z] = player.at;
            let cm = i64::from(game.mission().land.elevation(player.at));
            let y = i32::try_from((cm * METRE + cm.signum() * 50) / 100).unwrap();
            let local = LocalPosition([x, y, z]);
            let point = anchor.world_position(local).unwrap();
            assert_eq!(anchor.local_position(point), Some(local));
        }
        let inputs = reference.scripted();
        let events = journal.step(inputs).unwrap();
        assert_eq!(events, reference.step(inputs).unwrap());
        assert_eq!(journal.game().state(), reference.state());
        assert_eq!(
            journal.game().wildlife().tick(),
            wild.0 + u32::from(events.combat.is_none())
        );
        assert_eq!(
            journal.game().hunt().state().tick,
            combat.0 + u32::from(events.combat.is_some())
        );
    }
    assert_eq!(journal.game().state().stage, Stage::Won);
    assert_eq!(journal.game().hunt().state().tick, duration);
    assert_eq!(journal.game().digest(), reference.digest());
    assert_eq!(journal.game().trace(), reference.trace());
}
