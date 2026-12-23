use super::*;
use serde_json::json;
use taktvale_compound::{Asset, Bone, Geometry, Rotation};

fn ball() -> Asset {
    serde_json::from_value(json!({
        "version":1, "model":"test",
        "materials":[{"id":"wood","friction_permille":700,"restitution_permille":0}],
        "parts":[{"id":"case","damage_permille":1000}],
        "bodies":[{"id":"a","bone":"root",
            "mass":{"grams":1000,"center":[0,0,0],"inertia_g_cm2":[250000,250000,250000]},
            "shapes":[{"id":"ball","part":"case","material":"wood",
                "channels":{"ragdoll":"block"},"geometry":{"kind":"sphere","radius":1024}}]}]
    }))
    .unwrap()
}

fn at(height: f64) -> Frame {
    Frame {
        at: Vec3::Y * height,
        ..Frame::default()
    }
}

#[test]
fn axes_round_trip_near_half_turns_and_ignore_limb_stretch() {
    for axis in [Vec3::X, Vec3::Y, Vec3::Z, Vec3(1., -2., 3.).unit()] {
        for t in [
            0.,
            1.,
            std::f64::consts::PI - 1e-5,
            -std::f64::consts::PI,
            4.,
        ] {
            let q = Spin::from_turn(axis * t);
            let x = q.apply(Vec3::X);
            let y = q.apply(Vec3::Y);
            let p = Spin::axes(x, y * 2.).unwrap();
            assert!((p * q.inverse()).turn().length() < 1e-10);
            assert!((p.apply(Vec3::Z) - x.cross(y)).length() < 1e-10);
        }
    }
    assert!(Spin::axes(Vec3::Y, Vec3::Y).is_none());
}

#[test]
fn drops_settle_and_invalid_controls_leave_the_pose_untouched() -> Result<()> {
    let rig = Rig::compile(ball())?;
    let mut sim = Simulation::new(&rig, &[at(1.4)])?;
    let floor = Environment::default();
    for _ in 0..120 {
        sim.tick(&[Drive::Free], &floor)?;
        assert!(sim.lowest_point().unwrap() >= -1e-9);
    }
    assert!((sim.bodies[0].pose.at.1 - 0.25).abs() < 1e-9);
    assert_eq!(sim.contact_count(), 1);
    let before = sim.bodies[0].pose;
    assert!(sim.tick(&[], &floor).is_err());
    assert!(
        sim.tick(
            &[Drive::Wind {
                air: Vec3(f64::NAN, 0., 0.),
                rest: None
            }],
            &floor
        )
        .is_err()
    );
    assert!(sim.impulse(1, Vec3::ZERO, Vec3::X).is_err());
    assert_eq!(before, sim.bodies[0].pose);
    Ok(())
}

#[test]
fn release_inherits_motion_and_an_off_axis_kick_uses_inertia() -> Result<()> {
    let rig = Rig::compile(ball())?;
    let mut sim = Simulation::new(&rig, &[at(1.)])?;
    let next = Frame {
        at: Vec3(0.03, 1., 0.),
        ..at(1.)
    };
    sim.tick(&[Drive::Animated(next)], &Environment::default())?;
    assert!((sim.bodies[0].velocity.0 - 1.8).abs() < 1e-8);
    sim.impulse(0, next.at + Vec3::Y * 0.25, Vec3::X)?;
    assert!((sim.bodies[0].spin.2 + 10.).abs() < 1e-8);
    sim.tick(&[Drive::Free], &Environment::default())?;
    assert!(sim.bodies[0].pose.at.0 > 0.07 && sim.bodies[0].pose.rotation.turn().2 < -0.12);
    Ok(())
}

fn pendant() -> Asset {
    let mut a = ball();
    let mut b = a.bodies[0].clone();
    b.bone = "link".into();
    b.id = "b".into();
    b.mass.center = [0, -2048, 0];
    b.shapes[0].center = b.mass.center;
    b.shapes[0].id = "weight".into();
    a.bodies.push(b);
    a.joints.push(taktvale_compound::Joint {
        parent: "a".into(),
        child: "b".into(),
        parent_anchor: [0; 3],
        child_anchor: [0; 3],
        lower_deg: [0, 0, -18],
        upper_deg: [0, 0, 18],
        collide: false,
    });
    a
}

#[test]
fn release_preserves_stretched_pivots_and_seeds_bounded_momentum() -> Result<()> {
    let rig = Rig::compile(pendant())?;
    let frames = [
        Frame {
            rotation: Spin::from_turn(Vec3::X * 0.85),
            ..at(3.)
        },
        Frame {
            rotation: Spin::from_turn(Vec3::Z * -1.3),
            ..at(2.87)
        },
    ];
    let mut sim = Simulation::release(&rig, &frames, &frames)?;
    assert!(sim.joint_error() < 1e-10);
    sim.tick(&[Drive::Free; 2], &Environment::default())?;
    for (expected, got) in frames.into_iter().zip(sim.poses()) {
        assert!(got.at.1 < expected.at.1);
        assert!((expected.rotation.inverse() * got.rotation).turn().length() < 1e-9);
    }
    assert!(sim.joint_error() < 1e-10);

    let sim = Simulation::release(&rig, &[at(99.), at(98.)], &frames)?;
    for body in &sim.bodies {
        assert!((body.velocity.length() - 3.5).abs() < 1e-10);
        assert!((body.spin.length() - 3.).abs() < 1e-10);
    }
    assert!(Simulation::release(&rig, &frames[..1], &frames).is_err());
    assert!(Simulation::release(&rig, &[at(f64::NAN); 2], &frames).is_err());
    let mut spec = pendant();
    spec.joints[0].lower_deg[2] = 1;
    assert!(Simulation::release(&Rig::compile(spec)?, &frames, &frames).is_err());
    let mut spec = pendant();
    let layer = &mut spec.bodies[1].shapes[0].channels;
    layer.ragdoll = Response::Ignore;
    layer.cloth = Response::Block;
    assert!(Simulation::release(&Rig::compile(spec)?, &frames, &frames).is_err());
    Ok(())
}

#[test]
fn angular_spring_reacts_on_the_carrier_and_contacts_follow_the_fall() -> Result<()> {
    let pair = Rig::compile(pendant())?;
    let tilt = Frame {
        rotation: Spin::from_turn(Vec3::Z * 0.2),
        ..at(3.)
    };
    let mut sim = Simulation::new(&pair, &[at(3.), tilt])?;
    sim.tension(0, 1, 1., 0.);
    assert!(sim.bodies[0].spin.2 > 0.);
    assert!((sim.bodies[0].spin + sim.bodies[1].spin).length() < 1e-10);

    let rig = Rig::compile(ball())?;
    let mut obstacles = Environment::default();
    let mut blocker = Simulation::new(&rig, &[at(2.)])?;
    obstacles.follow(&blocker);
    let mut free = Simulation::new(&rig, &[at(2.42)])?;
    free.tick(&[Drive::Free], &obstacles)?;
    assert!(free.poses().next().unwrap().at.1 > 2.49);
    for _ in 0..90 {
        blocker.tick(&[Drive::Free], &Environment::default())?;
    }
    assert!(blocker.support(0).is_some());
    obstacles.follow(&blocker);
    let mut free = Simulation::new(&rig, &[at(2.42)])?;
    free.tick(&[Drive::Free], &obstacles)?;
    assert!(free.poses().next().unwrap().at.1 < 2.42);
    assert_eq!(free.contact_count(), 0);
    let mut free = Simulation::new(&rig, &[at(0.71)])?;
    free.tick(&[Drive::Free], &obstacles)?;
    assert!(free.poses().next().unwrap().at.1 > 0.74);
    Ok(())
}

#[test]
fn standing_capsules_are_one_way_and_never_count_as_floor() -> Result<()> {
    let rig = Rig::compile(ball())?;
    let origin = [1_i64 << 38, 0, -(1_i64 << 38)];
    let mut court = Environment::default();
    court.stand(
        taktvale_compound::Walk {
            feet: origin,
            radius: METRE / 4,
            height: METRE,
            delta: [0; 3],
            escape: 0,
        },
        origin,
    )?;
    let mut sim = Simulation::new(&rig, &[at(1.3)])?;
    for _ in 0..60 {
        sim.tick(&[Drive::Free], &court)?;
    }
    assert!((sim.poses().next().unwrap().at.1 - 1.25).abs() < 0.001);
    assert_eq!(sim.contact_count(), 1);
    assert!(sim.support(0).is_none());
    Ok(())
}

#[test]
fn vertical_cloth_contact_can_swing_away_from_the_floor() -> Result<()> {
    let mut a = pendant();
    let response = &mut a.bodies[1].shapes[0].channels;
    response.ragdoll = Response::Ignore;
    response.cloth = Response::Block;
    a.joints[0].lower_deg = [-80; 3];
    a.joints[0].upper_deg = [80; 3];
    let base = at(0.685);
    let mut sim = Simulation::new(&Rig::compile(a)?, &[base; 2])?;
    for _ in 0..20 {
        sim.tick(
            &[Drive::Animated(base), Drive::Free],
            &Environment::default(),
        )?;
        assert!(sim.lowest_point().unwrap() > -0.001);
        assert!(sim.joint_error() < 1e-8);
        assert!(sim.bodies[1].pose.rotation.turn().length() > 0.4);
    }
    Ok(())
}

#[test]
fn surface_friction_and_restitution_affect_different_axes() -> Result<()> {
    fn strike(friction: u16, restitution: u16) -> Result<Vec3> {
        let mut a = ball();
        a.materials[0].friction_permille = friction;
        a.materials[0].restitution_permille = restitution;
        let start = at(0.252);
        let mut sim = Simulation::new(&Rig::compile(a)?, &[start])?;
        sim.impulse(0, start.at, Vec3(1., -1., 0.))?;
        sim.tick(&[Drive::Free], &Environment::default())?;
        Ok(sim.bodies[0].velocity)
    }
    let ice = strike(0, 0)?;
    let cloth = strike(900, 0)?;
    let bounce = strike(0, 850)?;
    assert!(ice.0 > 0.95 && ice.1.abs() < 1e-8);
    assert!(cloth.0 < ice.0 - 0.15);
    assert!(bounce.1 > 0.65 && (bounce.0 - ice.0).abs() < 1e-10);
    Ok(())
}

#[test]
fn fixed_joint_respects_parent_space_and_wind() -> Result<()> {
    let a = pendant();
    let mut sim = Simulation::new(&Rig::compile(a)?, &[at(1.5); 2])?;
    let env = Environment::default();
    for _ in 0..90 {
        sim.tick(
            &[
                Drive::Animated(at(1.5)),
                Drive::Wind {
                    air: Vec3::X * 6.,
                    rest: None,
                },
            ],
            &env,
        )?;
        assert!(sim.joint_error() < 0.002);
        assert!(sim.bodies[1].pose.rotation.turn().2.to_degrees() <= 18.4);
    }
    assert!(sim.bodies[1].pose.rotation.turn().2.to_degrees() > 17.);
    Ok(())
}

#[test]
fn world_capsules_keep_local_precision_and_ignore_unrelated_layers() -> Result<()> {
    fn run(origin: Point, ignored: bool) -> Result<Frame> {
        let mut blocker = ball();
        let s = &mut blocker.bodies[0].shapes[0];
        s.geometry = Geometry::Capsule {
            radius: 1024,
            half_length: 2048,
        };
        if ignored {
            s.channels.ragdoll = Response::Overlap;
            s.channels.movement = Response::Block;
        }
        let pose = Pose {
            version: 1,
            model: "test".into(),
            bones: vec![Bone {
                id: "root".into(),
                position: [origin[0] + 10, origin[1] + 2049, origin[2]],
                rotation: Rotation([0, 0, 1, 1]),
            }],
            disabled_shapes: vec![],
            broken_parts: vec![],
        };
        let mut env = Environment::default();
        env.place(&Rig::compile(blocker)?, &pose, origin)?;
        let mut sim = Simulation::new(&Rig::compile(ball())?, &[at(1.7)])?;
        for _ in 0..100 {
            sim.tick(&[Drive::Free], &env)?;
        }
        Ok(sim.bodies[0].pose)
    }
    let local = run([0; 3], false)?;
    assert_eq!(local, run([1 << 44, -(1 << 43), 1 << 45], false)?);
    assert!((local.at.1 - 1. - 1. / METRE as f64).abs() < 1e-8);
    assert_eq!(run([0; 3], true)?.at.1, 0.25);
    Ok(())
}

#[test]
fn unsupported_blockers_are_not_replaced_with_a_bounding_sphere() -> Result<()> {
    let mut shape = ball();
    shape.bodies[0].shapes[0].geometry = Geometry::Box {
        half_extents: [120; 3],
    };
    assert!(Simulation::new(&Rig::compile(shape)?, &[Frame::default()]).is_err());
    Ok(())
}
