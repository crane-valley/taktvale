use taktvale_space::navigation::*;
use taktvale_space::{HEIGHT, LIMIT, METRE, Point, RADIUS, Solid};

const WEST: TileId = TileId { x: -1, z: 0 };
const EAST: TileId = TileId { x: 0, z: 0 };
const START: Point = centre(-4, 3);
const GOAL: Point = centre(3, 3);

const fn centre(x: i64, z: i64) -> Point {
    [x * METRE + METRE / 2, 0, z * METRE + METRE / 2]
}

fn seed(id: TileId) -> TileSeed {
    TileSeed {
        id,
        cells: u64::MAX,
        east: u64::MAX,
        south: u64::MAX,
    }
}

fn layout() -> [TileSeed; 3] {
    [seed(TileId { x: 5, z: 5 }), seed(EAST), seed(WEST)]
}

fn stamp(revision: u64) -> Revision {
    Revision {
        world: 42,
        revision,
    }
}

fn gate(id: u32, row: i64) -> Solid {
    Solid {
        id,
        min: [-32, 0, row * METRE],
        max: [32, METRE, (row + 1) * METRE],
    }
}

fn request(nav: &Nav, tick: u64) -> Request {
    Request {
        id: RequestId {
            entity: 10,
            generation: 3,
            sequence: tick,
        },
        stamp: nav.stamp(),
        start: START,
        goal: GOAL,
        eligible_tick: tick,
        budget: Budget {
            per_tick: 2,
            ..Budget::default()
        },
    }
}

fn finish(nav: &Nav, query: &mut Search) -> SearchStatus {
    while let Some(tick) = query.next_tick() {
        query.advance(nav, tick).unwrap();
    }
    query.status().clone()
}

fn route(nav: &Nav, query: Request) -> Path {
    let mut search = nav.begin(query).unwrap();
    let SearchStatus::Found(path) = finish(nav, &mut search) else {
        panic!("route rejected: {:?}", search.status());
    };
    path
}

fn grid(path: &Path) -> Vec<(i64, i64)> {
    path.waypoints
        .iter()
        .map(|&[x, _, z]| (x.div_euclid(METRE), z.div_euclid(METRE)))
        .collect()
}

#[test]
fn portable_crossing_fixture() {
    let base = layout();
    let mut nav = Nav::new(stamp(0), 0, &base, &[]).unwrap();
    let mut old = nav.begin(request(&nav, 10)).unwrap();
    let SearchStatus::Found(direct) = finish(&nav, &mut old) else {
        panic!("missing crossing");
    };
    assert_eq!(direct.steps, 7);
    assert_eq!(grid(&direct), (-4..=3).map(|x| (x, 3)).collect::<Vec<_>>());

    let fallen = gate(11, 3);
    let update = nav.commit(&[Edit::Upsert(fallen)]).unwrap();
    assert_eq!(
        update,
        Update {
            stamp: nav.stamp(),
            rebuilt: vec![WEST, EAST]
        }
    );
    assert!(!nav.is_current(direct.stamp));
    assert_eq!(
        old.advance(&nav, 20).unwrap(),
        &SearchStatus::Invalidated {
            wanted: direct.stamp,
            actual: nav.stamp()
        },
    );

    let detour = route(&nav, request(&nav, 20));
    assert_eq!(detour.steps, 9);
    assert_eq!(
        grid(&detour),
        [
            (-4, 3),
            (-3, 3),
            (-2, 3),
            (-1, 3),
            (-1, 2),
            (0, 2),
            (1, 2),
            (2, 2),
            (3, 2),
            (3, 3)
        ],
    );

    let mut stale = nav.begin(request(&nav, 30)).unwrap();
    stale.advance(&nav, 30).unwrap();
    let stale_checkpoint = stale.checkpoint().unwrap();

    let cabin = gate(14, 2);
    assert_eq!(
        nav.commit(&[Edit::Upsert(cabin)]).unwrap().rebuilt,
        [WEST, EAST]
    );
    assert!(matches!(
        nav.restore(stale_checkpoint),
        Err(RestoreError::Start(StartError::Stale { .. }))
    ));
    assert!(matches!(
        stale.advance(&nav, 31).unwrap(),
        SearchStatus::Invalidated { .. }
    ));

    let mut continuous = nav.begin(request(&nav, 40)).unwrap();
    for tick in 40..43 {
        assert_eq!(
            continuous.advance(&nav, tick).unwrap(),
            &SearchStatus::Pending
        );
    }
    assert_eq!(continuous.expanded(), 6);
    let checkpoint = continuous.checkpoint().unwrap();
    assert_eq!(checkpoint.slices, 3);
    let mut reordered_layout = base;
    reordered_layout.reverse();
    let recovered = Nav::new(stamp(2), 0, &reordered_layout, &[cabin, fallen]).unwrap();
    assert_eq!(recovered.solids().collect::<Vec<_>>(), [fallen, cabin]);
    let mut replayed = recovered.restore(checkpoint).unwrap();
    assert_eq!(continuous.expanded(), replayed.expanded());
    while let Some(tick) = continuous.next_tick() {
        assert_eq!(replayed.next_tick(), Some(tick));
        assert_eq!(
            continuous.advance(&nav, tick).unwrap(),
            replayed.advance(&recovered, tick).unwrap()
        );
        assert_eq!(continuous.expanded(), replayed.expanded());
    }
    assert_eq!(continuous.next_tick(), None);
    assert_eq!(replayed.checkpoint(), None);
    let SearchStatus::Found(path) = replayed.status() else {
        panic!("missing reopened route");
    };
    assert_eq!(path.steps, 9);
    assert_eq!(path.stamp.scope, stamp(2));
    assert_eq!(
        grid(path),
        [
            (-4, 3),
            (-3, 3),
            (-2, 3),
            (-1, 3),
            (-1, 4),
            (0, 4),
            (0, 3),
            (1, 3),
            (2, 3),
            (3, 3)
        ],
    );
}

#[test]
fn exact_contact_thin_obstacles_and_open_clearance() {
    let west = TileSeed {
        id: WEST,
        cells: 1 << 7,
        east: 1 << 7,
        south: 0,
    };
    let east = TileSeed {
        id: EAST,
        cells: 1,
        east: 0,
        south: 0,
    };
    let mut post = Solid {
        id: 1,
        min: [-1, 0, METRE / 2 + RADIUS],
        max: [1, 2 * METRE, METRE - 10],
    };
    let mut nav = Nav::new(stamp(0), 0, &[west, east], &[post]).unwrap();
    let issue = |nav: &Nav| Request {
        start: centre(-1, 0),
        goal: centre(0, 0),
        ..request(nav, 0)
    };
    assert_eq!(route(&nav, issue(&nav)).steps, 1);
    post.min[2] -= 1;
    nav.commit(&[Edit::Upsert(post)]).unwrap();
    let mut search = nav.begin(issue(&nav)).unwrap();
    assert_eq!(finish(&nav, &mut search), SearchStatus::Unreachable);
    nav.commit(&[Edit::Remove(post.id)]).unwrap();
    let reversed = Request {
        start: centre(0, 0),
        goal: centre(-1, 0),
        ..issue(&nav)
    };
    assert_eq!(route(&nav, reversed).steps, 1);

    let mut above = gate(2, 0);
    above.min[1] = HEIGHT;
    above.max[1] = HEIGHT + 64;
    nav.commit(&[Edit::Upsert(above)]).unwrap();
    assert_eq!(route(&nav, issue(&nav)).steps, 1);
    above.min[1] -= 1;
    nav.commit(&[Edit::Upsert(above)]).unwrap();
    let mut search = nav.begin(issue(&nav)).unwrap();
    assert_eq!(finish(&nav, &mut search), SearchStatus::Unreachable);
}

#[test]
fn endpoint_connectors_and_failures() {
    let mut nav = Nav::new(stamp(0), 0, &layout(), &[]).unwrap();
    let p = [-4 * METRE + 6, 0, 3 * METRE + 8];
    let q = [3 * METRE + 904, 0, 3 * METRE + 120];
    let r = Request {
        start: p,
        goal: q,
        ..request(&nav, 0)
    };
    let path = route(&nav, r);
    assert_eq!(path.waypoints.first(), Some(&p));
    assert_eq!(path.waypoints[1], [START[0], 0, p[2]]);
    assert_eq!(path.waypoints[path.waypoints.len() - 2], [q[0], 0, GOAL[2]]);
    assert_eq!(path.waypoints.last(), Some(&q));
    assert!(
        path.waypoints
            .windows(2)
            .all(|w| w[0][0] == w[1][0] || w[0][2] == w[1][2])
    );
    let same = route(&nav, Request { goal: p, ..r });
    assert_eq!(same.waypoints, [p]);
    assert_eq!(same.steps, 0);

    let cases = [
        ([LIMIT, 0, 0], EndpointIssue::OutsideWorld),
        ([0, 1, 0], EndpointIssue::WrongPlane),
        (centre(16, 0), EndpointIssue::Unloaded),
    ];
    for (goal, issue) in cases {
        assert_eq!(
            nav.begin(Request { goal, ..r }).err(),
            Some(StartError::InvalidEndpoint {
                endpoint: Endpoint::Goal,
                issue
            })
        );
    }
    let solid = Solid {
        id: 9,
        min: [START[0] - 8, 0, p[2] - 8],
        max: [START[0] + 8, METRE, p[2] + 8],
    };
    nav.commit(&[Edit::Upsert(solid)]).unwrap();
    assert_eq!(
        nav.begin(Request {
            stamp: nav.stamp(),
            ..r
        })
        .err(),
        Some(StartError::InvalidEndpoint {
            endpoint: Endpoint::Start,
            issue: EndpointIssue::Obstructed
        }),
    );
    assert_eq!(route(&nav, request(&nav, 0)).steps, 7);
    let unsupported = Nav::new(
        stamp(0),
        0,
        &[TileSeed {
            id: WEST,
            cells: 0,
            east: 0,
            south: 0,
        }],
        &[],
    )
    .unwrap();
    assert_eq!(
        unsupported.begin(request(&unsupported, 0)).err(),
        Some(StartError::InvalidEndpoint {
            endpoint: Endpoint::Start,
            issue: EndpointIssue::Unsupported
        }),
    );
}

#[test]
fn strict_tick_order_expiration_and_resource_caps() {
    let nav = Nav::new(stamp(0), 0, &layout(), &[]).unwrap();
    let r = request(&nav, 10);
    let mut search = nav.begin(r).unwrap();
    let checkpoint = search.checkpoint().unwrap();
    assert_eq!(
        search.advance(&nav, 9),
        Err(TickError::OutOfOrder {
            expected: 10,
            received: 9
        })
    );
    assert_eq!(search.expanded(), 0);
    assert_eq!(search.checkpoint(), Some(checkpoint));
    assert_eq!(search.advance(&nav, 10).unwrap(), &SearchStatus::Pending);
    assert_eq!(search.expanded(), 2);
    assert_eq!(
        search.advance(&nav, 12),
        Err(TickError::OutOfOrder {
            expected: 11,
            received: 12
        })
    );
    assert_eq!(
        search.advance(&nav, 10),
        Err(TickError::OutOfOrder {
            expected: 11,
            received: 10
        })
    );
    assert_eq!(search.expanded(), 2);
    assert!(matches!(
        nav.restore(Checkpoint {
            format: 100,
            ..checkpoint
        }),
        Err(RestoreError::UnsupportedFormat)
    ));
    assert!(matches!(
        nav.restore(Checkpoint {
            slices: u32::MAX,
            ..checkpoint
        }),
        Err(RestoreError::InvalidSlices)
    ));
    assert!(matches!(
        nav.restore(Checkpoint {
            request: Request { goal: r.start, ..r },
            slices: 1,
            ..checkpoint
        }),
        Err(RestoreError::AlreadyEnded)
    ));

    let budget = Budget {
        per_tick: 1,
        ..Budget::default()
    };
    let caps = [
        (
            Budget {
                expansions: 1,
                ..budget
            },
            Failure::ExpansionLimit,
        ),
        (
            Budget {
                frontier: 1,
                ..budget
            },
            Failure::FrontierLimit,
        ),
        (
            Budget {
                discovered: 1,
                frontier: 1,
                ..budget
            },
            Failure::DiscoveredLimit,
        ),
    ];
    for (budget, reason) in caps {
        let mut search = nav.begin(Request { budget, ..r }).unwrap();
        assert_eq!(
            search.advance(&nav, 10).unwrap(),
            &SearchStatus::Limited(reason)
        );
        assert_eq!(search.expanded(), 1);
        assert_eq!(search.checkpoint(), None);
    }
    assert_eq!(
        nav.begin(Request {
            eligible_tick: u64::MAX,
            ..r
        })
        .err(),
        Some(StartError::TickOverflow)
    );
    assert_eq!(
        nav.begin(Request {
            budget: Budget {
                per_tick: 0,
                ..budget
            },
            ..r
        })
        .err(),
        Some(StartError::InvalidBudget)
    );
}

#[test]
fn local_edit_moves_and_restores_only_endpoint_tiles() {
    let source = TileId { x: 5, z: 0 };
    let unaffected = TileId { x: 2, z: 0 };
    let tiles = [seed(WEST), seed(EAST), seed(source), seed(unaffected)];
    let mut a = Nav::new(stamp(0), 0, &tiles, &[]).unwrap();
    let mut b = Nav::new(stamp(0), 0, &tiles, &[]).unwrap();
    let s = gate(1, 3);
    let second = gate(2, 6);
    assert_eq!(
        a.commit(&[Edit::Upsert(s), Edit::Upsert(second)]),
        b.commit(&[Edit::Upsert(second), Edit::Upsert(s)])
    );
    assert_eq!(a.stamp().scope, stamp(1));
    assert_eq!(
        a.commit(&[Edit::Upsert(s)]).unwrap(),
        Update {
            stamp: a.stamp(),
            rebuilt: vec![]
        }
    );
    let mut moved = s;
    moved.min[0] += 5 * TILE_SIZE + 2 * METRE;
    moved.max[0] += 5 * TILE_SIZE + 2 * METRE;
    assert_eq!(
        a.commit(&[Edit::Upsert(moved)]).unwrap().rebuilt,
        [WEST, EAST, source]
    );
    assert_eq!(route(&a, request(&a, 0)).steps, 7);
    assert_eq!(
        a.commit(&[Edit::Remove(moved.id)]).unwrap().rebuilt,
        [source]
    );
}

#[test]
fn invalid_edits_leave_revision_and_geometry_untouched() {
    let all: Vec<_> = (0..9)
        .flat_map(|x| (0..8).map(move |z| seed(TileId { x, z })))
        .collect();
    let mut nav = Nav::new(stamp(0), 0, &all, &[]).unwrap();
    let big = Solid {
        id: 1,
        min: [0, 0, 0],
        max: [9 * TILE_SIZE, METRE, 8 * TILE_SIZE],
    };
    assert_eq!(
        nav.commit(&[Edit::Upsert(big)]),
        Err(WorldError::TooManyDirtyTiles)
    );
    assert_eq!(nav.stamp().scope, stamp(0));
    assert_eq!(nav.solids().len(), 0);
    let mut nav = Nav::new(stamp(0), 0, &layout(), &[]).unwrap();
    let s = gate(1, 3);
    assert_eq!(
        nav.commit(&[Edit::Upsert(s), Edit::Remove(s.id)]),
        Err(WorldError::DuplicateEdit(s.id))
    );
    assert_eq!(
        nav.commit(&[Edit::Upsert(s), Edit::Remove(7)]),
        Err(WorldError::MissingSolid(7))
    );
    assert_eq!(nav.stamp().scope, stamp(0));
    assert_eq!(route(&nav, request(&nav, 0)).steps, 7);

    let solids: Vec<_> = (1..=MAX_TILE_SOLIDS as u32).map(|id| gate(id, 3)).collect();
    let mut nav = Nav::new(stamp(0), 0, &[seed(WEST)], &solids).unwrap();
    let overflow = gate(solids.len() as u32 + 1, 3);
    assert_eq!(
        nav.commit(&[Edit::Upsert(overflow)]),
        Err(WorldError::TooManyTileSolids(WEST))
    );
    assert_eq!(nav.stamp().scope, stamp(0));
    assert_eq!(nav.solids().len(), MAX_TILE_SOLIDS);

    let mut nav = Nav::new(stamp(u64::MAX), 0, &layout(), &[]).unwrap();
    assert_eq!(
        nav.commit(&[Edit::Upsert(s)]),
        Err(WorldError::RevisionExhausted)
    );
    assert_eq!(nav.solids().len(), 0);
}

#[test]
fn a_star_agrees_with_an_independent_grid_breadth_first_reference() {
    use std::collections::VecDeque;
    let id = TileId { x: 0, z: 0 };
    let switches = [(1, 0), (1, 1), (1, 2), (1, 3), (2, 1)];
    for pattern in 0..1 << switches.len() {
        let mut walkable = [[true; 4]; 4];
        for (i, (x, z)) in switches.into_iter().enumerate() {
            if pattern & (1 << i) != 0 {
                walkable[z][x] = false;
            }
        }
        let mut cells = 0;
        for (z, row) in walkable.iter().enumerate() {
            for (x, &open) in row.iter().enumerate() {
                if open {
                    cells |= 1 << (z * 8 + x);
                }
            }
        }
        let nav = Nav::new(
            stamp(0),
            0,
            &[TileSeed {
                id,
                cells,
                east: cells,
                south: cells,
            }],
            &[],
        )
        .unwrap();
        let r = Request {
            start: centre(0, 0),
            goal: centre(3, 3),
            ..request(&nav, 0)
        };
        let mut search = nav.begin(r).unwrap();
        let actual = finish(&nav, &mut search);
        let mut distances = [[None; 4]; 4];
        distances[0][0] = Some(0);
        let mut queue = VecDeque::from([(0usize, 0usize)]);
        while let Some((x, z)) = queue.pop_front() {
            let distance = distances[z][x].unwrap() + 1;
            for (dx, dz) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                let (Some(tx), Some(tz)) = (x.checked_add_signed(dx), z.checked_add_signed(dz))
                else {
                    continue;
                };
                if tx < 4 && tz < 4 && walkable[tz][tx] && distances[tz][tx].is_none() {
                    distances[tz][tx] = Some(distance);
                    queue.push_back((tx, tz));
                }
            }
        }
        match distances[3][3] {
            Some(distance) => {
                assert!(matches!(actual, SearchStatus::Found(path) if path.steps == distance))
            }
            None => assert_eq!(actual, SearchStatus::Unreachable),
        }
    }
}

#[test]
fn same_revision_on_a_different_branch_invalidates_work() {
    let open = Nav::new(stamp(7), 0, &layout(), &[]).unwrap();
    let blocked = Nav::new(stamp(7), 0, &layout(), &[gate(1, 3)]).unwrap();
    let mut search = open.begin(request(&open, 1)).unwrap();
    search.advance(&open, 1).unwrap();
    let saved = search.checkpoint().unwrap();
    let wire = serde_json::to_vec(&saved).unwrap();
    let resumed = open
        .restore(serde_json::from_slice(&wire).unwrap())
        .unwrap();
    assert_eq!(resumed.checkpoint(), Some(saved));
    assert!(matches!(
        blocked.restore(saved),
        Err(RestoreError::Start(StartError::Stale { .. }))
    ));
    assert!(matches!(
        search.advance(&blocked, 2),
        Ok(SearchStatus::Invalidated { .. })
    ));
    assert!(matches!(
        blocked.begin(request(&open, 3)),
        Err(StartError::Stale { .. })
    ));
    let empty = Nav::new(stamp(7), 0, &[], &[]).unwrap();
    assert!(!empty.is_current(open.stamp()));
}

#[test]
fn route_cli_handles_edits_checkpoint_and_stale_inputs() {
    use serde_json::Value;
    use std::{fs, path::Path, process::Command};
    let exe = env!("CARGO_BIN_EXE_taktvale-party");
    let plan = Path::new(env!("CARGO_MANIFEST_DIR")).join("space/content/log-crossing.json");
    let check = std::env::temp_dir().join(format!("route-checkpoint-{}.json", std::process::id()));
    assert!(!check.exists());
    let file = check.to_str().unwrap();
    let run = |stage: &str, tail: &[&str], ok| {
        let r = Command::new(exe)
            .arg("route")
            .arg(&plan)
            .arg(stage)
            .args(tail)
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(r.status.success(), ok, "{result}");
        assert_eq!(result["ok"], ok);
        result
    };
    assert_eq!(run("0", &[], true)["steps"], 7);
    let fallen = run("1", &[], true);
    let built = run("2", &[], true);
    assert_eq!(fallen["steps"], 9);
    assert_eq!(built["steps"], 9);
    assert_ne!(built["waypoints"], fallen["waypoints"]);
    assert_eq!(run("3", &[], true)["status"], "unreachable");
    assert_eq!(run("4", &[], true)["steps"], 7);
    run("5", &[], false);
    run("0", &["save", "128", file], false);
    assert!(!check.exists());
    let saved = run("2", &["save", "3", file], true);
    assert_eq!(saved["status"], "pending");
    assert_eq!(saved["ticks"], 3);
    assert_eq!(saved["expanded"], 6);
    let bytes = fs::read(&check).unwrap();
    run("1", &["save", "1", file], false);
    assert_eq!(fs::read(&check).unwrap(), bytes);
    run("1", &["resume", file], false);
    assert_eq!(run("2", &["resume", file], true), built);
    fs::remove_file(check).unwrap();
}
