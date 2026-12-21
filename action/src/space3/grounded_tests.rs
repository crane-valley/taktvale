use super::*;
use crate::navigation::{
    Budget, Edit, Nav, Path, Request, RequestId, Revision, SearchStatus, TILE_SIZE, TileSeed,
};

fn floor(from_x: i64, to_x: i64) -> Solid {
    Solid {
        id: 1,
        min: [from_x, -METRE, -TILE_SIZE],
        max: [to_x, 0, TILE_SIZE],
    }
}

#[test]
fn signed_remainders_and_world_bounds() {
    let space = Space::new(vec![floor(-LIMIT, LIMIT - 1)]).unwrap();
    let north = space.spawn([REGION - 1, 0, 0]).unwrap();
    let (east, contacts) = space.advance_grounded(north, Axis::X, 1).unwrap();
    assert!(contacts.is_empty());
    assert_eq!(east.feet().region(), [1, 0, 0]);
    let (end, contacts) = space.advance_grounded(east, Axis::Z, -257).unwrap();
    assert!(contacts.is_empty());
    assert_eq!(end.feet().world(), [REGION, 0, -257]);
    assert_eq!(end.support(), Some(1));
    assert_eq!(end.vertical(), 0);

    let invalid = Err(GroundedError::Geometry(Error::InvalidInput));
    for amount in [i64::MIN, -385, 385, i64::MAX] {
        assert_eq!(space.advance_grounded(north, Axis::X, amount), invalid);
    }
    assert_eq!(space.advance_grounded(north, Axis::Y, 0), invalid);
    for (x, step) in [(LIMIT - 1, 1), (-LIMIT, -1)] {
        let body = space.spawn([x, 0, 0]).unwrap();
        assert_eq!(
            space.advance_grounded(body, Axis::X, step),
            Err(GroundedError::Geometry(Error::RegionOverflow))
        );
        assert_eq!(body.feet().world(), [x, 0, 0]);
    }
}

#[test]
fn tangent_contact_and_no_step_up() {
    let wall = Solid {
        id: 9,
        min: [RADIUS + 128, 0, -2048],
        max: [RADIUS + 129, HEIGHT, 2048],
    };
    let base = floor(-TILE_SIZE, TILE_SIZE);
    let space = Space::new(vec![base, wall, Solid { id: 7, ..wall }]).unwrap();
    let start = space.spawn([0; 3]).unwrap();
    let (tangent, exact) = space.advance_grounded(start, Axis::X, 128).unwrap();
    assert!(exact.is_empty());
    let (same, hit) = space.advance_grounded(tangent, Axis::X, 1).unwrap();
    assert_eq!(same, tangent);
    assert_eq!(
        hit,
        [Contact {
            solid: 7,
            axis: Axis::X,
            requested: 1,
            moved: 0,
            at: [128, 0, 0],
            step_up: 0,
        }]
    );
    let (parallel, hit) = space.advance_grounded(tangent, Axis::Z, -384).unwrap();
    assert_eq!(parallel.feet().world(), [128, 0, -384]);
    assert!(hit.is_empty());

    let reverse = space.spawn([wall.max[0] + RADIUS + 17, 0, 0]).unwrap();
    let (stopped, hit) = space.advance_grounded(reverse, Axis::X, -384).unwrap();
    assert_eq!(stopped.feet().world()[0], wall.max[0] + RADIUS);
    assert_eq!((hit[0].requested, hit[0].moved), (-384, -17));

    let lip = Solid {
        id: 7,
        min: [RADIUS, 0, -4000],
        max: [5000, 1024, 4000],
    };
    let low = Space::new(vec![base, lip]).unwrap();
    let (body, contact) = low.advance_grounded(start, Axis::X, 384).unwrap();
    assert!((1..384).contains(&body.feet().world()[0]));
    assert_eq!(body.feet().world()[1], 0);
    assert_eq!(contact[0].step_up, 0);
}

#[test]
fn current_space_certifies_endpoints_and_failures_keep_the_source() {
    let base = floor(-TILE_SIZE, 0);
    let ledge = Space::new(vec![base]).unwrap();
    let body = ledge.spawn([0; 3]).unwrap();
    assert_eq!(
        ledge.advance_grounded(body, Axis::X, 384),
        Err(GroundedError::UnsupportedEnd)
    );
    assert_eq!(body.feet().world(), [0; 3]);
    assert_eq!(
        Space::new(vec![])
            .unwrap()
            .advance_grounded(body, Axis::X, 0),
        Err(GroundedError::UnsupportedStart)
    );
    let replacement = Space::new(vec![Solid { id: 2, ..base }]).unwrap();
    assert_eq!(
        replacement
            .advance_grounded(body, Axis::X, 0)
            .unwrap()
            .0
            .support(),
        Some(2)
    );

    let intrusion = Solid {
        id: 3,
        min: [-1, 0, -1],
        max: [1, HEIGHT, 1],
    };
    let changed = Space::new(vec![base, intrusion]).unwrap();
    assert_eq!(
        changed.advance_grounded(body, Axis::X, -384),
        Err(GroundedError::Geometry(Error::InitialOverlap))
    );

    let right = Solid {
        id: 4,
        ..floor(384, TILE_SIZE)
    };
    let gap = Space::new(vec![base, right]).unwrap();
    assert_eq!(gap.spawn([192, 0, 0]).unwrap().support(), None);
    assert_eq!(
        gap.advance_grounded(body, Axis::X, 384)
            .unwrap()
            .0
            .support(),
        Some(4)
    );
}

fn path(nav: &Nav, start: Point, goal: Point) -> Path {
    let mut search = nav
        .begin(Request {
            id: RequestId {
                entity: 1,
                generation: 0,
                sequence: 1,
            },
            stamp: nav.stamp(),
            start,
            goal,
            eligible_tick: 1,
            budget: Budget::default(),
        })
        .unwrap();
    while let Some(tick) = search.next_tick() {
        search.advance(nav, tick).unwrap();
    }
    let SearchStatus::Found(path) = search.status() else {
        panic!("Expected a crossing path");
    };
    path.clone()
}

fn follow(space: &Space, path: &Path) -> (Body, Option<Contact>) {
    let mut body = space.spawn(path.waypoints[0]).unwrap();
    for &target in &path.waypoints[1..] {
        let start = body.feet().world();
        let (axis, index) = if start[0] == target[0] {
            (Axis::Z, 2)
        } else {
            (Axis::X, 0)
        };
        for _ in 0..(METRE + MAX_GROUNDED_TRAVEL - 1) / MAX_GROUNDED_TRAVEL {
            let remaining = target[index] - body.feet().world()[index];
            let step = remaining.clamp(-MAX_GROUNDED_TRAVEL, MAX_GROUNDED_TRAVEL);
            if step == 0 {
                break;
            }
            let (next, contacts) = space.advance_grounded(body, axis, step).unwrap();
            body = next;
            if let Some(&hit) = contacts.first() {
                return (body, Some(hit));
            }
        }
        assert_eq!(body.feet().world(), target);
    }
    (body, None)
}

#[test]
fn follows_the_actual_navigation_detour_after_the_log_edit() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../examples/log-crossing.json")).unwrap();
    let start = serde_json::from_value(fixture["start"].clone()).unwrap();
    let goal = serde_json::from_value(fixture["goal"].clone()).unwrap();
    let layout = fixture["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tile| {
            assert!(
                tile["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|row| row == "........")
            );
            TileSeed {
                id: serde_json::from_value(tile["id"].clone()).unwrap(),
                cells: u64::MAX,
                east: u64::MAX,
                south: u64::MAX,
            }
        })
        .collect::<Vec<_>>();
    let revision = Revision {
        world: fixture["world"].as_u64().unwrap(),
        revision: 0,
    };
    let mut nav = Nav::new(revision, 0, &layout, &[]).unwrap();
    let base = floor(-TILE_SIZE, TILE_SIZE);
    let direct = path(&nav, start, goal);
    let open = Space::new(vec![base]).unwrap();
    let (body, hit) = follow(&open, &direct);
    assert_eq!(body.feet().world(), goal);
    assert_eq!(hit, None);

    let log: Solid = serde_json::from_value(fixture["edits"][0][0]["upsert"].clone()).unwrap();
    nav.commit(&[Edit::Upsert(log)]).unwrap();
    assert!(!nav.is_current(direct.stamp));
    let changed = Space::new(vec![base, log]).unwrap();
    assert_eq!(follow(&changed, &direct).1.unwrap().solid, log.id);

    let detour = path(&nav, start, goal);
    assert!(detour.steps > direct.steps);
    let (body, hit) = follow(&changed, &detour);
    assert_eq!(body.feet().world(), goal);
    assert_eq!(hit, None);
}
