use super::*;

mod grounded;

fn floor() -> Solid {
    Solid {
        id: 1,
        min: [-20000, -4096, -20000],
        max: [20000, 0, 20000],
    }
}
const RIGHT: Input = Input {
    x: 1,
    z: 0,
    jump: false,
};

#[test]
fn normalize_across_regions_and_reject_all_overflows() {
    let p = Position::new([-1, -REGION, REGION + 1]).unwrap();
    assert_eq!(p.region(), [-1, -1, 1]);
    assert_eq!(p.local(), [262143, 0, 1]);
    for n in [-LIMIT, -REGION - 1, -1, 0, 1, REGION - 1, REGION, LIMIT - 1] {
        let p = Position::new([n; 3]).unwrap();
        assert_eq!(p.world(), [n; 3]);
        assert!(p.local()[0] < REGION as u32);
    }
    for n in [i64::MIN, -LIMIT - 1, LIMIT, i64::MAX] {
        assert_eq!(Position::new([n; 3]), Err(Error::RegionOverflow));
    }
    let empty = Space::new(vec![]).unwrap();
    let body = empty.spawn([LIMIT - 1, 0, 0]).unwrap();
    assert_eq!(empty.advance(body, RIGHT), Err(Error::RegionOverflow));
    let body = empty.spawn([0, -LIMIT, 0]).unwrap();
    assert_eq!(
        empty.advance(body, Input::default()),
        Err(Error::RegionOverflow)
    );
}

#[test]
fn spawn_must_clear_the_round_ends_and_sides() {
    let s = Space::new(vec![floor()]).unwrap();
    assert_eq!(s.spawn([0, 0, 0]).unwrap().support(), Some(1));
    assert_eq!(s.spawn([0, -1, 0]), Err(Error::InitialOverlap));
    assert_eq!(
        s.spawn([0, -4096 - HEIGHT + 1, 0]),
        Err(Error::InitialOverlap)
    );
    assert!(s.spawn([0, -4096 - HEIGHT, 0]).is_ok());
    assert!(s.spawn([20000 + RADIUS, -3000, 0]).is_ok());
    assert!(s.spawn([21090, -3000, 21090]).is_ok());
    assert_eq!(s.spawn([21080, -3000, 21080]), Err(Error::InitialOverlap));
    assert_eq!(Space::new(vec![floor(), floor()]), Err(Error::DuplicateId));
    assert_eq!(
        Space::new(vec![Solid { id: 0, ..floor() }]),
        Err(Error::InvalidBox)
    );
    assert_eq!(
        Space::new(vec![Solid {
            min: [1, 0, 0],
            ..floor()
        }]),
        Err(Error::InvalidBox)
    );
    assert_eq!(
        Space::new(vec![floor(); MAX_BOXES + 1]),
        Err(Error::TooManyBoxes)
    );
}

#[test]
fn step_requires_clearance_and_can_settle_on_a_rounded_edge() {
    let lip = Solid {
        id: 2,
        min: [RADIUS, 0, -4000],
        max: [5000, 1024, 4000],
    };
    let room = Space::new(vec![lip, floor()]).unwrap();
    let start = room.spawn([0; 3]).unwrap();
    let (mut body, c) = room.advance(start, RIGHT).unwrap();
    assert_eq!(c[0].step_up, 1024);
    assert_eq!(body.feet.world()[0], 384);
    assert!((1..1024).contains(&body.feet.world()[1]));
    for _ in 0..4 {
        body = room.advance(body, RIGHT).unwrap().0;
    }
    assert_eq!(body.feet.world(), [1920, 1024, 0]);
    let ceiling = Solid {
        id: 3,
        min: [-5000, HEIGHT + 24, -5000],
        max: [5000, 9000, 5000],
    };
    let low = Space::new(vec![lip, ceiling, floor()]).unwrap();
    let (body, c) = low.advance(start, RIGHT).unwrap();
    assert_eq!(c[0].step_up, 0);
    assert_eq!(body.feet.world()[1], 0);
    assert!(body.feet.world()[0] < 384);
    let (body, c) = low
        .advance(
            start,
            Input {
                jump: true,
                ..Input::default()
            },
        )
        .unwrap();
    assert_eq!(body.feet.world()[1], 24);
    assert_eq!(body.vertical(), 0);
    assert_eq!(c[0].solid, 3);
    let tall = Space::new(vec![
        floor(),
        Solid {
            max: [5000, STEP + 1, 4000],
            ..lip
        },
    ])
    .unwrap();
    assert_eq!(tall.advance(start, RIGHT).unwrap().1[0].step_up, 0);
}

#[test]
fn stable_ids_break_corner_ties_and_axis_sweeps_never_tunnel() {
    let wall = Solid {
        id: 7,
        min: [RADIUS + 5, -1, -20000],
        max: [RADIUS + 6, 9000, 20000],
    };
    let same = Solid { id: 4, ..wall };
    let back = Solid {
        id: 2,
        min: [-20000, 0, RADIUS + 3],
        max: [20000, 9000, RADIUS + 4],
    };
    let mut boxes = vec![floor(), wall, back, same];
    let a = Space::new(boxes.clone()).unwrap();
    boxes.reverse();
    let b = Space::new(boxes).unwrap();
    let start = a.spawn([0; 3]).unwrap();
    let input = Input {
        x: 1,
        z: 1,
        jump: false,
    };
    let (body, contacts) = a.advance(start, input).unwrap();
    assert_eq!(body.feet.world(), [5, 0, 3]);
    assert_eq!(
        contacts.iter().map(|c| c.solid).collect::<Vec<_>>(),
        [4, 2, 1]
    );
    assert_eq!((body, contacts), b.advance(start, input).unwrap());
    assert_eq!(a.sweep([0; 3], 0, 10000).moved, 5);
    assert_eq!(
        a.sweep([8000, 0, 0], 0, -10000).moved,
        2 * RADIUS + 6 - 8000
    );
    assert_eq!(
        a.advance(body, Input { x: 2, ..input }),
        Err(Error::InvalidInput)
    );
}

fn overlaps(s: &Solid, p: Point) -> bool {
    let gap = |a: i64, b: i64, l: i64, h: i64| (l - b).max(a - h).max(0);
    let dx = gap(p[0], p[0], s.min[0], s.max[0]);
    let dz = gap(p[2], p[2], s.min[2], s.max[2]);
    let dy = gap(p[1] + RADIUS, p[1] + HEIGHT - RADIUS, s.min[1], s.max[1]);
    dx * dx + dy * dy + dz * dz < RADIUS * RADIUS
}

#[test]
fn every_sweep_matches_an_independent_unit_walk() {
    let prop = Solid {
        id: 3,
        min: [-1200, -129, -1930],
        max: [127, 347, 77],
    };
    let room = Space::new(vec![prop]).unwrap();
    let mut seed = 103u32;
    let mut draw = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 8
    };
    let mut clipped = 0;
    for _ in 0..2400 {
        let p = [
            i64::from(draw() % 8000) - 4000,
            i64::from(draw() % 11000) - 8700,
            i64::from(draw() % 8000) - 4000,
        ];
        let axis = (draw() % 3) as usize;
        let amount = i64::from(draw() % 4609) - 2304;
        assert_eq!(room.clear(p), !overlaps(&prop, p));
        if overlaps(&prop, p) {
            continue;
        }
        let mut legal = 0;
        for step in 1..=amount.abs() {
            let mut next = p;
            next[axis] += step * amount.signum();
            if overlaps(&prop, next) {
                clipped += 1;
                break;
            }
            legal = step * amount.signum();
        }
        assert_eq!(
            room.sweep(p, axis, amount).moved,
            legal,
            "{p:?}, axis {axis}, amount {amount}"
        );
    }
    assert!(clipped > 50);
}

#[test]
fn distant_boxes_do_not_overflow_a_distance_square() {
    let prop = Solid {
        id: 1,
        min: [-LIMIT; 3],
        max: [-LIMIT + 1; 3],
    };
    let room = Space::new(vec![prop]).unwrap();
    let body = room.spawn([LIMIT - 1; 3]).unwrap();
    assert!(room.advance(body, Input::default()).is_ok());
}
