use taktvale_compound::*;

fn simple(g: Geometry) -> (Rig, Pose) {
    let mut a: Asset = decode(include_bytes!("../examples/ashwing.physics.json")).unwrap();
    a.bodies.truncate(1);
    a.joints.clear();
    a.bodies[0].shapes.truncate(1);
    a.bodies[0].shapes[0].geometry = g;
    let pose = Pose {
        version: 1,
        model: a.model.clone(),
        bones: vec![Bone {
            id: a.bodies[0].bone.clone(),
            position: [0; 3],
            rotation: Rotation::default(),
        }],
        disabled_shapes: vec![],
        broken_parts: vec![],
    };
    (Rig::compile(a).unwrap(), pose)
}
fn single(g: Geometry, origin: Point) -> World {
    let (r, mut p) = simple(g);
    p.bones[0].position = origin;
    let mut w = World::default();
    w.place("fixture", &r, &p).unwrap();
    w
}
fn ray(from: Point, to: Point) -> Ray {
    Ray {
        from,
        to,
        channel: Channel::Damage,
    }
}

#[test]
fn one_unit_threshold_is_exact_at_both_world_extremes() {
    for pivot in [-WORLD_LIMIT + 3 * REGION, 0, WORLD_LIMIT - 3 * REGION] {
        let w = single(Geometry::Sphere { radius: 1024 }, [pivot; 3]);
        for dx in [2047, 2048, 2049] {
            let p = Probe::ball(Channel::Movement, [pivot + dx, pivot, pivot], 1024);
            let hits = w.probe(p).unwrap().contacts;
            assert_eq!(hits.len(), usize::from(dx <= 2048));
            if !hits.is_empty() {
                assert_eq!(hits[0].tangent, dx == 2048);
            }
        }
        let q = w
            .probe(Probe::ball(
                Channel::Movement,
                [pivot + 2048, pivot + 1, pivot],
                1024,
            ))
            .unwrap();
        assert!(q.contacts.is_empty());
    }
}

#[test]
fn mixed_sign_corner_and_eight_cells_report_only_one_hit() {
    let w = single(
        Geometry::Box {
            half_extents: [10; 3],
        },
        [10; 3],
    );
    // On x = -y, the only contact is the corner of a cell the line never enters.
    let a = [-REGION, REGION, 0];
    let b = [REGION, -REGION, 0];
    for (s, t) in [(a, b), (b, a)] {
        let hits = w.trace(ray(s, t)).unwrap().hits;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].point, [0; 3]);
        assert_eq!(hits[0].tick, RAY_STEPS / 2);
    }
    let w = single(Geometry::Sphere { radius: 1024 }, [0; 3]);
    assert_eq!(w.occupied_cells(), 8);
    let q = w
        .probe(Probe {
            channel: Channel::Damage,
            a: [-100; 3],
            b: [100; 3],
            radius: 80,
            delta: [100; 3],
        })
        .unwrap();
    assert_eq!(
        (q.cells, q.candidates, q.exact_tests, q.contacts.len()),
        (8, 1, 1, 1)
    );
    let t = w.trace(ray([-REGION; 3], [REGION; 3])).unwrap();
    assert_eq!((t.candidates, t.exact_tests, t.hits.len()), (1, 1, 1));
}

#[test]
fn first_block_is_the_nearest_hit_with_a_stable_key_tie_break() {
    let (r, mut p) = simple(Geometry::Sphere { radius: 2 * METRE });
    for origin in [-WORLD_LIMIT + 100 * REGION, 0, WORLD_LIMIT - 100 * REGION] {
        let mut w = World::default();
        for (k, z) in [("far", 100), ("zeta", -300), ("beta", -300), ("middle", 4)] {
            p.bones[0].position = [origin, origin, origin + z * METRE];
            w.place(k, &r, &p).unwrap();
        }
        let from = [origin, origin, origin - 2048 * METRE];
        let to = [origin, origin, origin + 2048 * METRE];
        let t = w.trace(ray(from, to)).unwrap();
        assert_eq!(t.first_block, Some(0));
        assert_eq!(t.cells, 65);
        assert_eq!(
            t.hits
                .iter()
                .map(|h| h.key.instance.as_str())
                .collect::<Vec<_>>(),
            ["beta", "zeta", "middle", "far"]
        );
        assert_eq!(t.hits[0].point, [origin, origin, origin - 302 * METRE]);
        let reverse = w.trace(ray(to, from)).unwrap();
        assert_eq!(reverse.hits[0].key.instance, "far");
        assert_eq!(
            reverse.hits[0].point,
            [origin, origin, origin + 102 * METRE]
        );
    }
}

#[test]
fn exact_capsule_side_endcaps_parallel_and_zero_length_rays() {
    let w = single(
        Geometry::Capsule {
            half_length: 32,
            radius: 8,
        },
        [0; 3],
    );
    for (from, to, point) in [
        ([-100, 0, 0], [100, 0, 0], [-8, 0, 0]),
        ([0, -100, 0], [0, 100, 0], [0, -40, 0]),
        ([0, 100, 0], [0, -100, 0], [0, 40, 0]),
        ([0, 0, 0], [0, 0, 0], [0, 0, 0]),
        ([-30, 4, 8], [30, 4, 8], [0, 4, 8]),
        ([8, 64, 0], [8, -64, 0], [8, 32, 0]),
        ([10, 0, 0], [8, 0, 0], [8, 0, 0]),
    ] {
        let t = w.trace(ray(from, to)).unwrap();
        assert_eq!(t.hits[0].point, point);
    }
    assert!(
        w.trace(ray([-30, 4, 9], [30, 4, 9]))
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(
        w.trace(ray([0, 41, 0], [0, 41, 0]))
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn a_swept_segment_can_hit_away_from_its_endpoints() {
    let delta = [2000, 0, 0];
    for g in [
        Geometry::Capsule {
            radius: 21,
            half_length: 40,
        },
        Geometry::Sphere { radius: 15 },
        Geometry::Box {
            half_extents: [20; 3],
        },
        Geometry::Convex {
            points: vec![[-42, -42, -42], [63, 0, 0], [0, 63, 0], [0, 0, 63]],
        },
    ] {
        let w = single(g, [0; 3]);
        let p = Probe {
            channel: Channel::Movement,
            a: [-1000, -200, 0],
            b: [-1000, 200, 0],
            radius: 1,
            delta,
        };
        assert!(
            w.probe(Probe { delta: [0; 3], ..p })
                .unwrap()
                .contacts
                .is_empty()
        );
        for c in [p.a, p.b] {
            assert!(
                w.probe(Probe { a: c, b: c, ..p })
                    .unwrap()
                    .contacts
                    .is_empty()
            );
        }
        assert_eq!(w.probe(p).unwrap().contacts.len(), 1);
    }
}

#[test]
fn projections_agree_with_a_separate_axis_aligned_box_oracle() {
    let half = [24, 17, 19];
    let w = single(Geometry::Box { half_extents: half }, [0; 3]);
    for x in -6_i64..=6 {
        for z in -6_i64..=6 {
            for y in [-42, -20, 0, 13, 32] {
                let a = [x * 7, y, z * 7];
                let b = [a[0], y + 21, a[2]];
                let delta = [33, 0, 0];
                let p = Probe {
                    channel: Channel::Damage,
                    a,
                    b,
                    delta,
                    radius: 9,
                };
                let min = [a[0], a[1], a[2]];
                let max = [a[0] + 33, b[1], b[2]];
                let d2: i64 = (0..3)
                    .map(|i| (min[i] - half[i]).max(-half[i] - max[i]).max(0).pow(2))
                    .sum();
                let hits = w.probe(p).unwrap().contacts;
                assert_eq!(hits.len(), usize::from(d2 <= 81));
                if let Some(h) = hits.first() {
                    assert_eq!(h.tangent, d2 == 81);
                }
            }
        }
    }
}

#[test]
fn independent_short_sweep_and_long_ray_kernels_agree() {
    let mut seed = 219_u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(13);
        (seed >> 32) as i64 % 161 - 80
    };
    for shape in [
        Geometry::Sphere { radius: 19 },
        Geometry::Capsule {
            radius: 10,
            half_length: 43,
        },
        Geometry::Box {
            half_extents: [7, 28, 19],
        },
        Geometry::Convex {
            points: vec![[-40, 15, -10], [22, 35, -20], [-9, 3, 31], [4, -31, 2]],
        },
    ] {
        let (rig, mut pose) = simple(shape);
        pose.bones[0].rotation = Rotation([23, -25, 11, 42]);
        let mut w = World::default();
        w.place("target", &rig, &pose).unwrap();
        for _ in 0..600 {
            let q = ray([next(), next(), next()], [next(), next(), next()]);
            let probe = Probe {
                delta: std::array::from_fn(|i| q.to[i] - q.from[i]),
                ..Probe::ball(q.channel, q.from, 0)
            };
            let actual = w.trace(q).unwrap();
            assert_eq!(
                actual.hits.len(),
                w.probe(probe).unwrap().contacts.len(),
                "{q:?}"
            );
            if let Some(hit) = actual.hits.first() {
                let near = Probe::ball(Channel::Damage, hit.point, 2);
                assert!(!w.probe(near).unwrap().contacts.is_empty());
            }
        }
    }
}

#[test]
fn bounds_and_oversized_inputs_cannot_wrap_or_silently_miss() {
    let w = single(
        Geometry::Box {
            half_extents: [65536; 3],
        },
        [0; 3],
    );
    let n = i64::from(RAY_STEPS);
    assert!(w.trace(ray([0; 3], [n + 1; 3])).is_err());
    assert!(w.trace(ray([0; 3], [i64::MAX; 3])).is_err());
    assert!(
        w.trace(ray([-n / 2; 3], [n / 2; 3]))
            .unwrap()
            .first_block
            .is_some()
    );
    let p = Probe::ball(Channel::Movement, [0; 3], 2000);
    assert!(
        w.probe(Probe {
            delta: [REGION; 3],
            ..p
        })
        .is_err()
    );
    assert!(
        w.probe(Probe {
            b: [i64::MIN; 3],
            ..p
        })
        .is_err()
    );
    assert!(
        w.probe(Probe {
            delta: [i64::MAX; 3],
            ..p
        })
        .is_err()
    );
    assert!(w.probe(Probe { radius: -1, ..p }).is_err());
    assert!(
        w.probe(Probe::ball(Channel::Damage, [WORLD_LIMIT - 1; 3], 1))
            .is_err()
    );
    let walk = Walk {
        feet: [0; 3],
        radius: i64::MAX,
        height: 7168,
        delta: [1; 3],
        escape: 10,
    };
    assert!(w.walk(walk).is_err());
}

#[test]
fn a_push_cannot_tunnel_through_an_unrelated_blocker() {
    let (wall, mut wall_pose) = simple(Geometry::Box {
        half_extents: [5, 1000, 2000],
    });
    let mut w = single(
        Geometry::Box {
            half_extents: [500, 300, 900],
        },
        [0, 300, 0],
    );
    let walk = Walk {
        feet: [400, 0, 0],
        radius: 100,
        height: 600,
        delta: [0; 3],
        escape: 900,
    };
    let no_obstacle = w.walk(walk).unwrap();
    assert_eq!(no_obstacle.push, [200, 0, 0]);
    wall_pose.bones[0].position = [580, 300, 0];
    w.place("barrier", &wall, &wall_pose).unwrap();
    let result = w.walk(walk).unwrap();
    assert_eq!(result.initial.len(), 1);
    assert!(result.trapped);
    assert_eq!(result.feet, walk.feet);
}

#[test]
fn tangency_allows_sliding_and_a_thin_wall_blocks_fast_travel() {
    let w = single(
        Geometry::Box {
            half_extents: [1, 8192, 32768],
        },
        [0, 0, 0],
    );
    let walk = Walk {
        feet: [-15000, 0, 0],
        radius: 600,
        height: 4000,
        delta: [30000, 0, 5000],
        escape: 0,
    };
    let t = w.walk(walk).unwrap();
    assert_eq!(t.feet, [-601, 0, 5000]);
    assert_eq!(t.stops.len(), 1);
    assert_eq!(t.stops[0].axis, 0);
}

#[test]
fn sparse_coordinates_do_not_populate_the_gap_between_instances() {
    let (rig, mut p) = simple(Geometry::Sphere { radius: 10 });
    let mut w = World::default();
    for i in 0..32 {
        let x = -WORLD_LIMIT + (i64::from(i) << 45) + 200;
        p.bones[0].position = [x, 200, 200];
        w.place(&format!("actor-{i}"), &rig, &p).unwrap();
    }
    assert_eq!(w.occupied_cells(), 32);
    let q = w.probe(Probe::ball(Channel::Damage, [200; 3], 10)).unwrap();
    assert_eq!(q.candidates, 1);
    assert_eq!(q.contacts[0].key.instance, "actor-16");
    let gap = w
        .probe(Probe::ball(Channel::Damage, [REGION + 200, 200, 200], 10))
        .unwrap();
    assert_eq!((gap.candidates, gap.exact_tests), (0, 0));
}

#[test]
fn largest_allowed_coordinates_and_differences_do_not_overflow() {
    let pivot = WORLD_LIMIT - 1024 * REGION;
    let big = 1 << 16;
    let n = i64::from(RAY_STEPS);
    for g in [
        Geometry::Capsule {
            half_length: big,
            radius: big,
        },
        Geometry::Box {
            half_extents: [big; 3],
        },
        Geometry::Convex {
            points: vec![
                [-big; 3],
                [big, big, -big],
                [-big, big, big],
                [big, -big, big],
            ],
        },
    ] {
        let w = single(g, [pivot; 3]);
        let t = w
            .trace(ray(
                [pivot - n / 2, pivot + n / 2, pivot - n / 2],
                [pivot + n / 2, pivot - n / 2, pivot + n / 2],
            ))
            .unwrap();
        assert_eq!(t.hits.len(), 1);
        assert!(t.cells < 500);
        let t = w
            .trace(ray(
                [pivot - big; 3],
                [pivot - big + n, pivot - big + n, pivot - big + n],
            ))
            .unwrap();
        assert_eq!(t.hits.len(), 1);
        let q = Probe {
            a: [pivot - big, pivot, pivot - big],
            b: [pivot - big, pivot + big, pivot - big],
            delta: [big, big, big],
            channel: Channel::Damage,
            radius: big,
        };
        assert_eq!(w.probe(q).unwrap().contacts.len(), 1);
    }
}
