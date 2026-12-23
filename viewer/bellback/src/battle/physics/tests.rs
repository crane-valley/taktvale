use super::*;
use taktvale_action::frontier::{Journal, Stage, compose};

#[test]
fn a_real_knockdown_keeps_the_seam_and_uses_one_way_cloth_contacts() -> Result<()> {
    let brief: compose::Brief =
        serde_json::from_slice(include_bytes!("../../../examples/knockdown/brief.json"))?;
    let save = compose::compose(brief.mission, &brief.sheet)
        .map_err(|v| anyhow::anyhow!("{:?}", v))?
        .save;
    let mut play = Journal::new(save.mission.clone()).map_err(anyhow::Error::msg)?;
    let mut models = Encounter::default();
    let mut ensembles = Vec::new();
    for profile in ["calm", "combat", "breeze", "gale"] {
        ensembles.push(Ensemble::new(
            Settings {
                impulse_percent: 100,
                wind_percent: 100,
            },
            kinetics::Style::default(),
            Weather::read(profile)?,
        )?);
    }
    let mut previous = None;
    let mut down = 0;
    let mut attack_delta = 0.0_f64;
    let mut weather_delta = 0.0_f64;
    for input in 0..1247 {
        let before = *play.game().hunt().state();
        let (events, checks) = play
            .inspect(save.at(input).map_err(anyhow::Error::msg)?)
            .map_err(anyhow::Error::msg)?;
        if play.game().state().stage != Stage::Encounter {
            continue;
        }
        let h = play.game().hunt();
        if events.combat.is_some() {
            models.advance(&before, h, &checks);
        }
        for sim in &mut ensembles {
            sim.advance(&models, h, input + 1, Default::default())?;
            for a in sim.people.iter().flatten() {
                assert!(a.solver.joint_error() < 0.008, "detached at {input}");
                assert!(
                    a.solver.lowest_point().unwrap() > -0.002,
                    "floor at {input}"
                );
            }
        }
        for (slot, person) in ensembles[0].people.iter().enumerate() {
            let actor = person.as_ref().unwrap();
            let base = &actor.frames;
            for sim in &ensembles[1..] {
                let test = &sim.people[slot].as_ref().unwrap().frames;
                for i in 0..binding::COUNT {
                    if i != MANTLE {
                        assert_eq!(base[i], test[i], "wind leaked at {input}")
                    }
                }
            }
            let hem = |i: usize| {
                ensembles[i].people[slot].as_ref().unwrap().frames[MANTLE].point(binding::HEM)
            };
            attack_delta = attack_delta.max((hem(1) - hem(0)).length());
            weather_delta = weather_delta.max((hem(3) - hem(0)).length());
            if slot == 0 {
                if let Some(old) = previous
                    .as_ref()
                    .filter(|_| (1102..=1247).contains(&(input + 1)))
                {
                    check_transition(old, base, input + 1);
                }
                previous = Some(*base);
                match input + 1 {
                    1007 => {
                        assert_eq!(events.combat.as_ref().unwrap().down, [0]);
                        assert_eq!(actor.down_ticks, 1);
                    }
                    1100 => {
                        assert!(base[TORSO].at.1 < 0.23 && base[HEAD].at.1 < 0.65);
                        assert!(actor.solver.contact_count() > 0);
                    }
                    1101 => {
                        assert!(actor.rise.is_none());
                        check_return_paths(*base);
                    }
                    1102 => assert_eq!(actor.rise.as_ref().unwrap().age, 0),
                    1126 => {
                        let palm = base[binding::LEFT + 1].point(-Vec3::Y * 0.244);
                        assert!(palm.1 < 0.11 && base[TORSO].at.1 < 0.25);
                    }
                    1154 => {
                        assert_eq!(actor.rise.as_ref().unwrap().label(), "rise");
                        assert!((0.39..0.62).contains(&base[TORSO].at.1));
                    }
                    1204 => assert_eq!(actor.rise.as_ref().unwrap().label(), "step"),
                    1246 => {
                        let rise = actor.rise.as_ref().unwrap();
                        assert_eq!(rise.label(), "ready");
                        assert!((rise.focus - ensembles[0].homes[slot]).length() < 1e-6);
                        assert!(base[TORSO].at.1 > 0.76);
                    }
                    1247 => {
                        assert!(actor.rise.is_none());
                        assert_eq!(events.combat.as_ref().unwrap().stood, [0]);
                        assert_eq!(actor.down_ticks, 0);
                        assert!(base[TORSO].at.1 > 0.7);
                    }
                    _ => {}
                }
                down += u32::from(actor.down_ticks > 0);
            }
        }
    }
    assert_eq!(down, 240);
    assert!(attack_delta > 0.02 && weather_delta > 0.1);
    Ok(())
}

fn check_return_paths(source: [Frame; binding::COUNT]) {
    let p = source[TORSO].at;
    let origin = Vec3(p.0, 0., p.2);
    for (home, guardian) in [
        (origin, origin + Vec3::X * 5.),
        (origin + Vec3::X * 2., origin + Vec3::X),
        (origin + Vec3::Z * 4., origin - Vec3::Z * 5.),
    ] {
        let mut rise = rise::Rise::start(source, home, -Vec3::Z, guardian);
        let mut pose = source;
        for t in (0..=rise::TICKS).rev() {
            pose = rise.solve(t, guardian, &pose);
            assert_eq!(rise.focus, origin);
            assert_ne!(rise.label(), "step");
        }
        assert!(pose[TORSO].at.1 > 0.76);
    }
    for (turn, label) in [(1.5, "roll"), (-1.5, "brace")] {
        let mut rest = source;
        rest[TORSO].rotation = crate::dynamics::Spin::from_turn(Vec3::X * turn);
        let mut rise = rise::Rise::start(rest, origin, -Vec3::Z, origin - Vec3::Z * 5.);
        assert_eq!(rise.label(), label);
        let mut pose = rest;
        for t in (0..=rise::TICKS).rev() {
            // Cross the antipode at the middle of the turn.
            let target = origin + Vec3((f64::from(t) - 78.) * 0.03, 0., 4.);
            let next = rise.solve(t, target, &pose);
            let delta = (pose[TORSO].rotation.inverse() * next[TORSO].rotation)
                .turn()
                .length();
            assert!(delta < 0.36, "heading flipped at {t}");
            pose = next;
        }
        assert!(pose[TORSO].at.1 > 0.76);
    }
}

fn check_transition(old: &[Frame; binding::COUNT], now: &[Frame; binding::COUNT], t: u32) {
    use binding::{LEFT, RIGHT, SABRE};
    assert!(
        (now[HEAD].at - old[HEAD].at).length() < 0.1,
        "head popped at {t}"
    );
    for i in [
        LEFT,
        RIGHT,
        LEFT + 1,
        RIGHT + 1,
        LEFT + 2,
        RIGHT + 2,
        LEFT + 3,
        RIGHT + 3,
        SABRE,
    ] {
        let delta = (now[i].rotation * old[i].rotation.inverse())
            .turn()
            .length();
        assert!(delta < 0.55, "bone {i} turned {delta} at {t}");
    }
    if t == 1247 {
        return;
    }
    let hilt = now[SABRE];
    let wrist = now[RIGHT + 1].point(-Vec3::Y * 0.244);
    assert!(
        (hilt.at - wrist).length() < 0.002,
        "sabre lost the grip at {t}"
    );
    let blade = hilt.rotation.apply(Vec3::Y);
    assert!((hilt.at + blade * 0.975).1 > 0.05);
    for (i, min_distance) in [(HEAD, 0.50), (RIGHT + 3, 0.26), (RIGHT + 2, 0.26)] {
        let to = now[i].at - hilt.at;
        let along = to.dot(blade).clamp(0.165, 1.);
        assert!(
            (to - blade * along).length() > min_distance,
            "blade crossed bone {i} at {t}"
        );
    }
    if t >= 1176 {
        let planted = [LEFT + 2, RIGHT + 2].into_iter().any(|i| {
            let toe = |f: Frame| f.point(-Vec3::Y * 0.354);
            let a = toe(now[i]);
            (a.1 - 0.119).abs() < 0.002 && (a - toe(old[i])).length() < 0.005
        });
        assert!(planted, "neither boot planted at {t}");
    }
}

#[test]
fn both_presentation_rigs_embed_the_reviewed_cook() {
    for (bytes, source) in [
        (
            WARDEN,
            include_bytes!("../../../examples/warden.physics.json").as_slice(),
        ),
        (
            guardian::ASSET,
            include_bytes!("../../../examples/bellback-fall.physics.json").as_slice(),
        ),
    ] {
        let authored = Rig::read_json(source).unwrap();
        let runtime = Rig::from_cooked(bytes).unwrap();
        assert_eq!(bytes, authored.cook());
        assert_eq!(
            serde_json::to_vec(authored.asset()).unwrap(),
            serde_json::to_vec(runtime.asset()).unwrap()
        );
    }
}
