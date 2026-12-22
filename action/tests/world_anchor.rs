use taktvale_action::{
    room3::{Leg, Reject, Room, SAMPLE},
    space3::{
        Displacement, Error, LIMIT, LocalPosition, LocalTick, METRE, Point, Position, REGION,
        TickSpan, WorldAnchor, WorldTick,
    },
};

fn position(point: Point) -> Position {
    Position::new(point).unwrap()
}

#[test]
fn stored_parts_round_trip_only_in_canonical_form() {
    for point in [
        [-LIMIT, 0, LIMIT - 1],
        [-REGION - 1, -REGION, -REGION + 1],
        [-1, 0, 1],
        [REGION - 1, REGION, REGION + 1],
    ] {
        let stored = position(point);
        let decoded = Position::from_parts(stored.region(), stored.local()).unwrap();
        assert_eq!(decoded.world(), point);
        assert_eq!(decoded, stored);
    }
    for axis in 0..3 {
        for invalid in [REGION as u32, REGION as u32 + 1, u32::MAX] {
            let mut local = [0; 3];
            local[axis] = invalid;
            assert_eq!(
                Position::from_parts([-1, 0, i32::MAX], local),
                Err(Error::RegionOverflow)
            );
        }
    }
}

#[test]
fn displacements_and_squared_distances_cover_the_entire_world() {
    let low = position([-LIMIT; 3]);
    let high = position([LIMIT - 1; 3]);
    let span = (1_i64 << 50) - 1;
    assert_eq!(high.delta_from(low), Displacement([span; 3]));
    assert_eq!(low.delta_from(high), Displacement([-span; 3]));
    assert_eq!(low.checked_offset(Displacement([span; 3])), Ok(high));
    assert_eq!(high.checked_offset(Displacement([-span; 3])), Ok(low));
    assert_eq!(low.distance_squared(high), 3 * ((1_u128 << 50) - 1).pow(2));
    assert_eq!(low.distance_squared(high), high.distance_squared(low));
    assert_eq!(low.distance_squared(low), 0);
    let next = high.checked_offset(Displacement([-1, -2, -3])).unwrap();
    assert_eq!(high.distance_squared(next), 14);
    for (source, step) in [(low, -1), (high, 1), (low, i64::MIN), (high, i64::MAX)] {
        for i in 0..3 {
            let mut offset = [0; 3];
            offset[i] = step;
            assert_eq!(
                source.checked_offset(Displacement(offset)),
                Err(Error::RegionOverflow)
            );
        }
    }
}

#[test]
fn signed_local_displacements_are_independent_of_region_remainders() {
    let base = position([-REGION, -1, REGION - 1]);
    let anchor = WorldAnchor::new(base);
    let local = LocalPosition([-1, 1, 1]);
    let world = anchor.world_position(local).unwrap();
    assert_eq!(world.region(), [-2, 0, 1]);
    assert_eq!(world.local(), [REGION as u32 - 1, 0, 0]);
    assert_eq!(anchor.local_position(world), Some(local));
    for step in [i32::MIN, -1, 0, 1, i32::MAX] {
        let local = LocalPosition([step; 3]);
        let mapped = anchor.world_position(local).unwrap();
        assert_eq!(mapped.delta_from(base), Displacement([i64::from(step); 3]));
        assert_eq!(anchor.local_position(mapped), Some(local));
    }
    for outside in [i64::from(i32::MIN) - 1, i64::from(i32::MAX) + 1] {
        let outside = base.checked_offset(Displacement([0, 0, outside])).unwrap();
        assert_eq!(anchor.local_position(outside), None);
    }
    let edge = WorldAnchor::new(position([0, -LIMIT, LIMIT - 1]));
    for step in [[0, -1, 0], [0, 0, 1]] {
        assert_eq!(
            edge.world_position(LocalPosition(step)),
            Err(Error::RegionOverflow)
        );
    }
}

#[test]
fn tick_spans_exclude_the_final_boundary_and_reject_exhaustion() {
    let first = (1_u64 << 32) - 2;
    let span = TickSpan::new(WorldTick(first), LocalTick(0)..LocalTick(u32::MAX)).unwrap();
    for local in [0, 1, 2, u32::MAX - 1] {
        let world = WorldTick(first + u64::from(local));
        assert_eq!(span.world_tick(LocalTick(local)), Some(world));
        assert_eq!(span.local_tick(world), Some(LocalTick(local)));
    }
    assert_eq!(span.local_tick(WorldTick(first - 1)), None);
    assert_eq!(span.local_tick(WorldTick(first + (1 << 32))), None);
    assert_eq!(span.world_tick(LocalTick(u32::MAX)), None);
    assert_eq!(span.resume_at(span.end_world(), LocalTick(0)), None);
    let end = TickSpan::new(WorldTick(u64::MAX - 1), LocalTick(7)..LocalTick(8)).unwrap();
    assert_eq!(end.world_tick(LocalTick(6)), None);
    assert_eq!(end.world_tick(LocalTick(7)), Some(WorldTick(u64::MAX - 1)));
    assert_eq!(end.world_tick(LocalTick(8)), None);
    assert_eq!(end.end_world(), WorldTick(u64::MAX));
    assert_eq!(end.local_tick(end.end_world()), None);
    assert_eq!(end.resume_at(end.end_world(), LocalTick(9)), None);
    let short = TickSpan::new(WorldTick(0), LocalTick(1)..LocalTick(3)).unwrap();
    assert_eq!(short.resume_at(WorldTick(1), LocalTick(4)), None);
    assert_eq!(short.resume_at(WorldTick(2), LocalTick(3)), None);
    assert_eq!(short.local_tick(WorldTick(u64::from(u32::MAX))), None);
    let next = short.resume_at(short.end_world(), LocalTick(4)).unwrap();
    assert_eq!(next.local_tick(short.end_world()), Some(LocalTick(3)));
}

#[test]
fn emberford_resumes_after_combat_and_recovery_without_advancing_wildlife() {
    check_hunt_clock(1, 3524);
    check_hunt_clock(2, 3251);
}

fn check_hunt_clock(rules: u8, returned: u32) {
    use taktvale_action::frontier::{Game, Journal, Mission, SAMPLE, Save, Stage};

    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    mission.rules = rules;
    let mut reference = Game::new(mission.clone()).unwrap();
    let mut journal = Journal::new(mission).unwrap();
    let first = (1_u64 << 32) - 1801;
    // Entry is on input 900. Combat includes the return input.
    let duration = returned - 900;
    let travel = TickSpan::new(WorldTick(first), LocalTick(0)..LocalTick(901)).unwrap();
    let fight = TickSpan::new(travel.end_world(), LocalTick(0)..LocalTick(duration)).unwrap();
    let home = travel
        .resume_at(
            fight.end_world(),
            LocalTick(reference.mission().ticks - duration),
        )
        .unwrap();
    let anchor = WorldAnchor::new(position([-LIMIT + 2 * REGION, 0, LIMIT - 2 * REGION]));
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

fn sample() -> Room {
    Room::read(SAMPLE.as_bytes()).unwrap()
}

fn shifted(point: Point, offset: Point) -> Point {
    std::array::from_fn(|i| point[i] + offset[i])
}

// Exercise the normal scene decoder, capsule sweep, pickups and return plane.
fn check_route(original: &Room, offset: Point) -> (bool, usize) {
    let spawn = position(shifted(original.scene().spawn, offset));
    let placed = original.relocated(spawn).unwrap();
    let bytes = serde_json::to_vec(placed.scene()).unwrap();
    let placed = Room::read(&bytes).unwrap();
    assert_ne!(placed.layout_id(), original.layout_id());
    assert_eq!(
        placed.scene().return_y,
        original.scene().return_y + offset[1]
    );
    assert_eq!(placed.inputs(), original.inputs());
    let restored = placed.relocated(original.initial().body.feet()).unwrap();
    assert_eq!(restored.scene(), original.scene());
    assert_eq!(restored.layout_id(), original.layout_id());

    let mut a = original.initial();
    let mut b = placed.initial();
    let first_tick = (1_u64 << 32) - 2;
    let anchor = WorldAnchor::new(spawn);
    let end = LocalTick(u32::try_from(placed.inputs().len()).unwrap());
    let clock = TickSpan::new(WorldTick(first_tick), LocalTick(0)..end).unwrap();
    let mut returns = 0;
    assert_eq!(b.body.feet(), spawn);
    for &input in original.inputs() {
        let (expected, mut events) = original.step(a, input).unwrap();
        let (actual, observed) = placed.step(b, input).unwrap();
        for contact in &mut events.contacts {
            contact.at = shifted(contact.at, offset);
        }
        assert_eq!(observed, events, "events at tick {}", a.tick);
        returns += usize::from(observed.returned);
        let relative = LocalPosition(std::array::from_fn(|i| {
            i32::try_from(expected.body.feet().world()[i] - original.scene().spawn[i]).unwrap()
        }));
        assert_eq!(
            actual.body.feet().world(),
            shifted(expected.body.feet().world(), offset)
        );
        assert_eq!(anchor.local_position(actual.body.feet()), Some(relative));
        assert_eq!(anchor.world_position(relative), Ok(actual.body.feet()));
        assert_eq!(actual.body.support(), expected.body.support());
        assert_eq!(actual.body.vertical(), expected.body.vertical());
        assert_eq!(actual.lit, expected.lit);
        assert_eq!(actual.tick, expected.tick);
        assert_eq!(
            clock.world_tick(LocalTick(b.tick)),
            Some(WorldTick(first_tick + u64::from(a.tick)))
        );
        a = expected;
        b = actual;
    }
    assert_eq!(clock.end_world(), WorldTick(first_tick + u64::from(a.tick)));
    assert_eq!(clock.local_tick(clock.end_world()), None);
    assert_eq!(original.complete(a), placed.complete(b));
    (placed.complete(b), returns)
}

#[test]
fn lantern_tor_replays_at_all_eight_world_corners_and_across_region_seams() {
    let room = sample();
    assert_eq!(room.inputs().len(), 306);
    // Flush one face of the authored extent against each selected world edge.
    for x in [-LIMIT + 12 * METRE, LIMIT - 1 - 12 * METRE] {
        for y in [-LIMIT + 4 * METRE, LIMIT - 1 - 21504] {
            for z in [-LIMIT + 14 * METRE, LIMIT - 1 - 14 * METRE] {
                assert_eq!(check_route(&room, [x, y, z]), (true, 0));
            }
        }
    }
    for offset in [[-REGION - 1, -1, REGION + 1], [REGION + 1, 1, -REGION - 1]] {
        assert_eq!(check_route(&room, offset), (true, 0));
    }
}

#[test]
fn a_fall_resets_to_the_shifted_spawn_on_the_same_tick() {
    let mut scene = sample().scene().clone();
    scene.route = vec![Leg {
        ticks: 160,
        x: 0,
        z: 1,
        jump: false,
    }];
    let room = Room::new(scene).unwrap();
    let far = LIMIT - REGION;
    assert_eq!(check_route(&room, [far, -far, far]), (false, 1));
}

#[test]
fn invalid_placement_rejects_each_kind_of_authored_coordinate_atomically() {
    let original = sample();
    let id = original.layout_id();
    for offset in [
        [-LIMIT + 12 * METRE - 1, 0, 0],
        [LIMIT - 12 * METRE, 0, 0],
        [0, -LIMIT + 4 * METRE - 1, 0],
    ] {
        let target = position(shifted(original.scene().spawn, offset));
        assert_eq!(
            original.relocated(target).err(),
            Some(Reject::Geometry(Error::RegionOverflow))
        );
    }
    assert_eq!(original.layout_id(), id);
    let mut scene = original.scene().clone();
    scene.beacons[0].at[2] = LIMIT - 1;
    let outlier = Room::new(scene).unwrap();
    let target = position(shifted(outlier.scene().spawn, [0, 0, 1]));
    assert_eq!(
        outlier.relocated(target).err(),
        Some(Reject::Geometry(Error::RegionOverflow))
    );
}

#[test]
fn a_valid_room_can_move_between_opposite_ends_without_a_local_cast() {
    let room = sample();
    let west = position([-LIMIT + REGION, 0, 0]);
    let east = position([LIMIT - REGION, 0, 0]);
    let first = room.relocated(west).unwrap();
    let second = first.relocated(east).unwrap();
    assert_eq!(second.scene(), room.relocated(east).unwrap().scene());
    assert_eq!(second.relocated(west).unwrap().scene(), first.scene());
    assert_eq!(WorldAnchor::new(west).local_position(east), None);
}
