//! Public navigation workers must preserve the per-tick and per-request results.
use serde_json::Value;
use std::process::Command;
use taktvale_action::{
    navigation::{
        Budget, Nav, Request, RequestId, Revision, SearchStatus, TileId, TileSeed,
        jobs::{self, Delivery},
    },
    space3::{METRE, Point},
};

fn graph() -> Nav {
    let tiles = [-1, 0].map(|x| TileSeed {
        id: TileId { x, z: 0 },
        cells: u64::MAX,
        east: u64::MAX,
        south: u64::MAX,
    });
    Nav::new(
        Revision {
            world: 37,
            revision: 0,
        },
        0,
        &tiles,
        &[],
    )
    .unwrap()
}

fn centre(x: i64, z: i64) -> Point {
    [x * METRE + METRE / 2, 0, z * METRE + METRE / 2]
}

fn request(nav: &Nav, entity: u64) -> Request {
    let row = (entity % 8) as i64;
    Request {
        id: RequestId {
            entity,
            generation: 1,
            sequence: 2,
        },
        stamp: nav.stamp(),
        start: centre(-6, row),
        goal: centre(6, row),
        eligible_tick: u64::from(u32::MAX) - 3,
        budget: Budget {
            per_tick: 2,
            expansions: 256,
            ..Budget::default()
        },
    }
}

#[test]
fn reversed_inputs_and_delivery_preserve_full_results_at_the_group_limit() {
    let nav = graph();
    let mut group = (1..=32)
        .rev()
        .map(|id| request(&nav, id))
        .collect::<Vec<_>>();
    group[0].goal = group[0].start;
    group[1].budget.expansions = 4;
    let mut expected = vec![];
    for &req in group.iter().rev() {
        let mut search = nav.begin(req).unwrap();
        let mut ticks = 0;
        while let Some(tick) = search.next_tick() {
            search.advance(&nav, tick).unwrap();
            ticks += 1;
        }
        expected.push((req.id, ticks, search.expanded(), search.status().clone()));
    }
    assert!(matches!(expected[30].3, SearchStatus::Limited(_)));
    for (workers, mode) in [
        (0, Delivery::Direct),
        (1, Delivery::Reverse),
        (2, Delivery::Late),
        (4, Delivery::Direct),
    ] {
        let (reports, work) = jobs::group(&nav, &group, workers, mode).unwrap();
        let actual = reports
            .into_iter()
            .map(|row| (row.id, row.slices, row.expanded, row.status))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
        assert_eq!(work.slices, work.inline + work.applied);
        assert_eq!(work.issued, work.applied + work.expired + work.superseded);
        assert_eq!(work.graph_copies, u32::from(workers != 0));
        assert_eq!(work.expansions, expected.iter().map(|v| v.2).sum::<u32>());
        if mode == Delivery::Reverse {
            assert!(work.reversed_batches > 0);
        }
        if mode == Delivery::Late {
            assert!(work.expired > 0);
            assert_eq!(work.expired, work.inline);
        }
        group.reverse();
    }
}

#[test]
fn refuses_invalid_groups_before_starting_work() {
    let nav = graph();
    let base = request(&nav, 1);
    let mut other = request(&nav, 2);
    let fail = |jobs: &[Request]| assert!(jobs::group(&nav, jobs, 2, Delivery::Direct).is_err());
    fail(&[]);
    fail(&[base; 33]);
    fail(&[base, base]);
    other.eligible_tick += 1;
    fail(&[base, other]);
    other = request(&nav, 2);
    other.budget.expansions = 16384;
    fail(&[base, other]);
    other.budget.expansions = u32::MAX;
    fail(&[base, other]);
    other = request(&nav, 2);
    other.start[0] = i64::MIN;
    fail(&[base, other]);
    assert!(jobs::group(&nav, &[base], 5, Delivery::Direct).is_err());
}

fn cli(stage: &str, workers: &str, mode: &str, success: bool) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "route",
            "examples/log-crossing.json",
            stage,
            "group",
            "examples/trail-parties.json",
            workers,
            mode,
        ])
        .output()
        .unwrap();
    assert_eq!(result.status.success(), success, "{result:?}");
    let response: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(response["ok"], success);
    response
}

#[test]
fn group_cli_matches_the_original_query_across_all_five_stages() {
    for stage in ["0", "1", "2", "3", "4"] {
        let result = Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["route", "examples/log-crossing.json", stage])
            .output()
            .unwrap();
        assert!(result.status.success());
        let reference: Value = serde_json::from_slice(&result.stdout).unwrap();
        let direct = cli(stage, "0", "direct", true);
        assert_eq!(direct["routes"].as_array().unwrap().len(), 4);
        for field in ["status", "expanded", "ticks", "waypoints", "steps"] {
            assert_eq!(
                direct["routes"][0][field], reference[field],
                "{stage} {field}"
            );
        }
        for mode in ["reverse", "late"] {
            let trial = cli(stage, "2", mode, true);
            for field in ["routes", "stamp", "updates", "budget", "stage"] {
                assert_eq!(direct[field], trial[field], "{stage} {field}");
            }
        }
        if stage == "3" {
            assert_eq!(direct["routes"][0]["status"], "unreachable");
            assert_eq!(direct["routes"][3]["status"], "found");
        }
    }
    cli("3", "5", "direct", false);
    cli("3", "1", "maybe", false);
}
#[test]
fn a_large_frontier_returns_to_inline_execution_without_losing_the_quota() {
    let mut tiles = vec![];
    for x in 0..4 {
        for z in 0..4 {
            tiles.push(TileSeed {
                id: TileId { x, z },
                cells: u64::MAX,
                east: u64::MAX,
                south: u64::MAX,
            });
        }
    }
    let nav = Nav::new(
        Revision {
            world: 75,
            revision: 0,
        },
        0,
        &tiles,
        &[],
    )
    .unwrap();
    let mut q = request(&nav, 1);
    q.start = centre(0, 0);
    q.goal = centre(31, 31);
    q.budget = Budget {
        per_tick: 32,
        ..Budget::default()
    };
    let (a, counts) = jobs::group(&nav, &[q], 2, Delivery::Direct).unwrap();
    assert!(matches!(a[0].status, SearchStatus::Found(_)));
    assert!(counts.applied > 0 && counts.inline > 0);
    let mut check = nav.begin(q).unwrap();
    while let Some(tick) = check.next_tick() {
        check.advance(&nav, tick).unwrap();
    }
    assert_eq!(&a[0].status, check.status());
    assert_eq!(counts.expansions, check.expanded());
}
