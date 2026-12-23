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
                match input + 1 {
                    1007 => {
                        assert_eq!(events.combat.as_ref().unwrap().down, [0]);
                        assert_eq!(actor.down_ticks, 1);
                    }
                    1100 => {
                        assert!(base[TORSO].at.1 < 0.23 && base[HEAD].at.1 < 0.65);
                        assert!(actor.solver.contact_count() > 0);
                    }
                    1247 => {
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
