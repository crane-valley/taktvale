use super::*;
use taktvale_action::space3::{LIMIT as WORLD_LIMIT, METRE, Position, REGION};

#[test]
fn canonical_region_uses_the_fraction_on_both_sides_of_zero() {
    assert_eq!((LIMIT, CELL, GRID), (WORLD_LIMIT, REGION, METRE));
    for cell in [-(1_i64 << 31) + 2, -1, 0, 1, (1 << 31) - 3] {
        for shift in [-1, 0, 1] {
            let base = [cell * CELL + shift; 3];
            let eye = Point::new(base, [-0.25 / 4096., 0., 0.25 / 4096.], [0; 3]);
            assert_eq!(eye.grid, base);
            let expected = Position::new([base[0] - 1, base[1], base[2]]).unwrap();
            assert_eq!(eye.region(), expected.region().map(i64::from));
        }
    }
}

#[test]
fn both_views_cross_seams_then_rebase_in_place_before_one_seeks() -> Result<()> {
    let scene = Scene::read(None)?;
    let plan = Plan::example(&scene)?;
    let frames = plan.resolve(&scene)?;
    for (lane, steps) in frames.iter().enumerate() {
        let source = &plan.views[lane];
        let site = source.anchor;
        assert_ne!(steps[0].eye_region, steps[1].eye_region);
        assert_ne!(steps[1].snapshot.origin, steps[2].snapshot.origin);
        assert_ne!(steps[2].snapshot.origin, steps[3].snapshot.origin);
        for frame in &steps[1..4] {
            assert_eq!(frame.eye, steps[1].eye);
            assert_eq!(frame.aim, steps[1].aim);
            assert_eq!(frame.resolved.eye, steps[1].resolved.eye);
            assert_eq!(frame.resolved.aim, steps[1].resolved.aim);
        }
        for sample in steps {
            let packet = &sample.snapshot;
            let origin = Position::new(packet.origin).unwrap();
            let world = Position::new(sample.eye.grid).unwrap();
            assert_eq!(world.delta_from(origin).0, packet.eye.grid);
            let mut damaged = Snapshot::encode(sample.eye, sample.aim, site, Origin::Region);
            damaged.origin[0] += 1;
            let moved = damaged.resolve(site, sample.reference);
            assert_ne!(moved.eye, sample.reference.eye);
        }
    }
    assert!(frames[0][4].cut && frames[0][4].tick < frames[0][3].tick);
    assert!(!frames[1][4].cut && frames[1][4].tick > frames[1][3].tick);
    Ok(())
}

#[test]
fn all_cameras_keep_sub_grid_motion_even_at_opposite_corners() -> Result<()> {
    let scene = Scene::read(None)?;
    let mut plan = Plan::example(&scene)?;
    for name in scene.cameras.keys() {
        for mask in 0..8 {
            let a = &mut plan.views[0];
            a.anchor = std::array::from_fn(|i| {
                if mask & (1 << i) == 0 {
                    -LIMIT + 2 * CELL
                } else {
                    LIMIT - 2 * CELL - 1
                }
            });
            a.camera = name.clone();
            let shot = scene.cameras[name];
            for mode in [Origin::Region, Origin::Eye, Origin::Site] {
                let step = Step {
                    tick: 0,
                    origin: mode,
                    cut: false,
                    offset: [0; 3],
                };
                let got = a.frame(&scene, step)?.resolved;
                assert_eq!(got.eye, shot.eye);
                assert_eq!(got.aim, shot.aim);
            }
        }
    }
    Ok(())
}

#[test]
fn reject_out_of_domain_inputs_before_rendering() -> Result<()> {
    let scene = Scene::read(None)?;
    let good = Plan::example(&scene)?;
    for n in [
        i64::MIN,
        -LIMIT,
        -LIMIT + 2 * CELL - 1,
        LIMIT - 2 * CELL,
        LIMIT,
        i64::MAX,
    ] {
        let mut bad = good.clone();
        bad.views[1].anchor[1] = n;
        assert!(bad.resolve(&scene).is_err());
    }
    for n in 0..9 {
        let mut plan = good.clone();
        match n {
            0 => plan.version = 2,
            1 => plan.views[1].camera = "missing".into(),
            2 => plan.views[0].frames[1].tick = scene.end() + 1,
            3 => plan.views[1].frames[0].tick = u32::MAX,
            4 => plan.views[1].frames[5].offset[2] = i32::MIN,
            5 => plan.views[0].frames[0].offset[0] = i32::MAX,
            6 => plan.views[0].frames.clear(),
            7 => plan.views.iter_mut().for_each(|v| v.frames.clear()),
            _ => {
                for view in &mut plan.views {
                    view.frames.resize(MAX_FRAMES + 1, view.frames[0]);
                }
            }
        }
        assert!(plan.resolve(&scene).is_err(), "case {n}");
    }
    Ok(())
}

#[test]
fn move_the_sample_step_inward_for_authored_cameras_at_the_limit() -> Result<()> {
    let mut scene = Scene::read(None)?;
    let fixed = scene.cameras.get_mut("camp").unwrap();
    fixed.eye[0] = 24.;
    fixed.aim[0] = 64.;
    scene.validate()?;
    let plan = Plan::example(&scene)?;
    let tracks = plan.resolve(&scene)?;
    assert_ne!(tracks[1][0].eye_region, tracks[1][1].eye_region);
    assert_eq!(tracks[1][1].resolved.eye[0], 24.);
    Ok(())
}
