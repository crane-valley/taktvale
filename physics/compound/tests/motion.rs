use taktvale_compound::*;

fn whip() -> (Rig, Pose, Pose, Probe, Probe) {
    let json: serde_json::Value = decode(include_bytes!("../examples/whip.json")).unwrap();
    (
        Rig::read(include_bytes!("../examples/ashwing.physics.json")).unwrap(),
        serde_json::from_value(json["pose"].clone()).unwrap(),
        serde_json::from_value(json["end_pose"].clone()).unwrap(),
        serde_json::from_value(json["probes"][0]["probe"].clone()).unwrap(),
        serde_json::from_value(json["probes"][1]["probe"].clone()).unwrap(),
    )
}
#[test]
fn interior_tail_crossing_is_detected_even_with_clear_endpoints() {
    let (rig, start, end, hit, miss) = whip();
    let mut world = World::default();
    for pose in [&start, &end] {
        world.place("actor", &rig, pose).unwrap();
        assert!(world.probe(hit).unwrap().contacts.is_empty());
        for j in world.joint_pairs("actor").unwrap() {
            assert_eq!(j.parent_anchor, j.child_anchor);
        }
    }
    for t in [
        rig.transition(&start, &end).unwrap(),
        rig.transition(&end, &start).unwrap(),
    ] {
        let touches = t.probe(hit).unwrap();
        assert_eq!(touches.len(), 1);
        assert_eq!(touches[0].key.shape, "tail-1-hull");
        assert_eq!(touches[0].evidence, Evidence::Sample);
        assert!(t.probe(miss).unwrap().is_empty());
    }
}

#[test]
fn relative_motion_handles_both_movers_and_identical_travel() {
    let (rig, mut start, _, _, _) = whip();
    let mut end = start.clone();
    for pose in [&mut start, &mut end] {
        pose.disabled_shapes = rig
            .asset()
            .bodies
            .iter()
            .flat_map(|b| b.shapes.iter())
            .filter(|s| s.id != "front-left-foot")
            .map(|s| s.id.clone())
            .collect();
    }
    let foot = end.bones.iter_mut().find(|b| b.id == "front-left").unwrap();
    foot.position[0] += 12 * METRE;
    let t = rig.transition(&start, &end).unwrap();
    let mut query = Probe::ball(Channel::Movement, [4 * METRE, 1000, 7168], 64);
    let contact = t.probe(query).unwrap();
    assert_eq!(contact[0].evidence, Evidence::Sweep);
    query.delta[0] = 12 * METRE;
    assert!(t.probe(query).unwrap().is_empty());
    query.delta[0] = -12 * METRE;
    assert_eq!(t.probe(query).unwrap()[0].evidence, Evidence::Sweep);
}

#[test]
fn no_silent_fallback_on_unsupported_pose_changes() {
    let (rig, start, mut end, p, _) = whip();
    end.broken_parts.push("tail".into());
    assert!(rig.transition(&start, &end).is_err());
    end.broken_parts.clear();
    end.bones[0].rotation = Rotation([1, 0, 0, 32]);
    let track = rig.transition(&start, &end).unwrap();
    assert!(track.probe(p).is_ok());
    assert!(
        track
            .probe(Probe {
                channel: Channel::Movement,
                ..p
            })
            .is_err()
    );
    end.bones[0].rotation = Rotation([0, 0, 0, -9]);
    assert!(
        rig.transition(&start, &end)
            .unwrap()
            .probe(Probe {
                channel: Channel::Movement,
                ..p
            })
            .is_ok()
    );
    end.bones[0].position[0] = 2 * REGION;
    assert!(rig.transition(&start, &end).is_err());
}

#[test]
fn a_near_tangent_interval_can_remain_uncertain() {
    let (rig, from, to, _, _) = whip();
    let t = rig.transition(&from, &to).unwrap();
    // The outermost extent only touches at an instant between samples.
    // One more grid unit of separation is rejected by the swept bounds.
    let end_y = 14336 + 1360 + 256;
    let miss = Probe::ball(Channel::Attack, [123, end_y + 1, -25500], 256);
    assert!(t.probe(miss).unwrap().is_empty());
    let p = Probe::ball(Channel::Attack, [123, end_y, -25500], 256);
    let hits = t.probe(p).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].evidence, Evidence::Uncertain);
}
