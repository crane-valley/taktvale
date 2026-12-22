use super::*;
use crate::{
    navigation::{Budget, Revision, TileId, TileSeed},
    space3::{METRE, Solid},
};

fn graph(solids: &[Solid]) -> Nav {
    let layout = [-1, 0].map(|x| TileSeed {
        id: TileId { x, z: 0 },
        cells: u64::MAX,
        east: u64::MAX,
        south: u64::MAX,
    });
    Nav::new(
        Revision {
            world: 5,
            revision: 8,
        },
        0,
        &layout,
        solids,
    )
    .unwrap()
}

fn request(nav: &Nav) -> Request {
    Request {
        stamp: nav.stamp(),
        id: RequestId {
            entity: 5,
            generation: 2,
            sequence: 17,
        },
        start: [-14336, 0, 14336],
        goal: [14336, 0, 14336],
        eligible_tick: 45,
        budget: Budget {
            per_tick: 2,
            ..Budget::default()
        },
    }
}

#[test]
fn same_id_cannot_install_work_for_a_different_goal_budget_or_branch() -> io::Result<()> {
    let open = graph(&[]);
    let closed = graph(&[Solid {
        id: 20,
        min: [-32, 0, 3 * METRE],
        max: [32, METRE, 4 * METRE],
    }]);
    let base = request(&open);
    let mut pool = Workers::open(1)?;
    let mut planner = Planner::new(Delivery::Direct);
    for (nav, replacement) in [
        (&closed, request(&closed)),
        (
            &open,
            Request {
                goal: base.start,
                ..base
            },
        ),
        (
            &open,
            Request {
                budget: Budget {
                    per_tick: 1,
                    ..base.budget
                },
                ..base
            },
        ),
        (
            &open,
            Request {
                id: RequestId {
                    generation: 3,
                    ..base.id
                },
                ..base
            },
        ),
        (
            &open,
            Request {
                eligible_tick: 44,
                ..base
            },
        ),
    ] {
        let original = open.begin(base).unwrap();
        let batch = planner.on(&mut pool).prepare(&open, 45, &[original])?;
        let mut current = nav.begin(replacement).unwrap();
        let mut reference = nav.begin(replacement).unwrap();
        if replacement.eligible_tick == 44 {
            advance(&mut current, nav, 44)?;
            advance(&mut reference, nav, 44)?;
        }
        batch.apply(nav, std::slice::from_mut(&mut current))?;
        advance(&mut reference, nav, 45)?;
        assert_eq!(current.checkpoint(), reference.checkpoint());
        assert_eq!(current.expanded(), reference.expanded());
        assert_eq!(current.status(), reference.status());
    }
    let work = planner.finish()?;
    assert_eq!(work.superseded, 5);
    assert_eq!(work.inline, 5);
    assert_eq!(work.applied, 0);
    Ok(())
}

#[test]
fn single_slice_at_the_last_world_tick_never_schedules_a_successor() -> io::Result<()> {
    let nav = graph(&[]);
    let mut job = request(&nav);
    job.goal = job.start;
    job.eligible_tick = u64::MAX;
    job.budget.expansions = 2;
    for delivery in [Delivery::Direct, Delivery::Reverse, Delivery::Late] {
        let (done, counts) = group(&nav, &[job], 2, delivery)?;
        assert_eq!(counts.expansions, 1);
        assert_eq!(counts.expired, u32::from(delivery == Delivery::Late));
        assert_eq!(done[0].slices, 1);
        assert!(matches!(done[0].status, SearchStatus::Found(_)));
    }
    Ok(())
}
