use super::*;
use serde_json::{Value, json};

fn hearth(edit: impl FnOnce(&mut Value)) -> io::Result<Mission> {
    let mut v: Value = serde_json::from_str(HEARTH)?;
    edit(&mut v);
    Mission::read(&serde_json::to_vec(&v)?)
}

#[test]
fn unheated_sample_keeps_its_digest_and_rejects_unavailable_actions() -> io::Result<()> {
    let m = Mission::read(SAMPLE.as_bytes())?;
    let mut live = Live::new(&m)?;
    assert!(live.step([Action::Tend; 4]).is_err());
    assert!(live.step([Action::Haul; 4]).is_err());
    assert_eq!(live.tick(), 0);
    live.guide_to(m.ticks())?;
    let r = live.summary()?;
    assert_eq!(
        r["plan_sha256"],
        "45743d52701a3b78c9cb708d2a43caedb90643d225b2c3b63aa6a6ed9cd7159d"
    );
    assert_eq!(
        r["trace_sha256"],
        "28642adb26d5ee1a2a7adfff5edbb536e4ac7fc00bec2834acf4ffb61a944907"
    );
    assert!(r["state"].get("fire").is_none());
    assert_eq!([Action::Build as u8, Action::Tend as u8], [6, 7]);
    assert_eq!(Action::decode(7)?, Action::Tend);
    assert_eq!(Action::decode(8)?, Action::Haul);
    assert!(Action::decode(9).is_err());
    Ok(())
}

#[test]
fn reject_unbounded_cold_rules_blocked_hearths_and_repeated_tending() {
    for (field, value) in [
        ("hearth", json!([0, 0, 9216])),
        ("hearth", json!([0, 0, 512])),
        ("hearth", json!([i64::MAX, 0, 0])),
        ("hearth", json!([2048, 1, 11008])),
        ("radius", json!(0)),
        ("radius", json!(MAX_RADIUS + 1)),
        ("fuel_ticks", json!(0)),
        ("fuel_ticks", json!(MAX_TICKS + 1)),
        ("pulse_ticks", json!(0)),
        ("pulse_ticks", json!(MAX_TICKS + 1)),
        ("warmth_max", json!(0)),
        ("warmth_max", json!(256)),
        ("cold_from", json!(180)),
        ("fuel", json!(1)),
    ] {
        assert!(
            hearth(|v| v["survival"][field] = value.clone()).is_err(),
            "{field} {value}"
        );
    }
    assert!(
        hearth(|v| {
            v.as_object_mut().unwrap().remove("survival");
        })
        .is_err()
    );
    assert!(hearth(|v| v["orders"][6]["count"] = json!(2)).is_err());
    assert!(hearth(|v| v["survival"] = Value::Null).is_err());
}

#[test]
fn arbitration_burn_window_and_warmth_are_integer_turns() -> io::Result<()> {
    let m = hearth(|_| {})?;
    let mut r = Record::new(&m)?;
    r.advance_to(34)?;
    let before = r.state();
    let t = r.advance()?.frame;
    let after = t.after;
    assert_eq!(t.commands.len(), 2);
    assert_eq!(t.commands[0].seat, 3);
    assert_eq!(
        t.commands[0].outcome,
        Outcome::Tended {
            timber: 1,
            burn_until: 94
        }
    );
    assert_eq!(t.commands[1].outcome, Outcome::AlreadyLit);
    assert_eq!(before.terrain, after.terrain);
    assert_eq!(before.request, after.request);
    assert_eq!(after.supplies.revision, 3);
    assert_eq!(after.fire.unwrap().tended_by, Some(3));
    r.advance_to(41)?;
    assert_eq!(r.state().fire.unwrap().warmth, [3, 3, 4, 3]);
    r.advance_to(94)?;
    let fire = r.state().fire.unwrap();
    assert!(fire.lit(93) && !fire.lit(94));
    r.advance_to(99)?;
    assert_eq!(r.state().fire.unwrap().tended_by, Some(4));
    assert_eq!(r.state().supplies.timber, 0);
    r.advance_to(m.ticks())?;
    assert_eq!(r.state().fire.unwrap().warmth, [2; 4]);
    assert_eq!(r.summary()["success"], true);
    Ok(())
}

#[test]
fn a_single_step_avoids_exposure_and_first_exposure_survives_reheating() -> io::Result<()> {
    assert!(within([0, 0, 0], [3, 0, 4], 5));
    assert!(!within([0, 0, 0], [5, 0, 1], 5));
    let m = hearth(|v| {
        v["orders"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["tick"] != 48);
        v["orders"]
            .as_array_mut()
            .unwrap()
            .push(json!({"seat":4,"tick":71,"action":"east"}));
    })?;
    let mut r = Record::new(&m)?;
    r.advance_to(71)?;
    assert_eq!(
        r.state().fire.unwrap().exposed_at,
        [None, None, None, Some(70)]
    );
    r.advance_to(m.ticks())?;
    assert_eq!(r.state().fire.unwrap().warmth, [2; 4]);
    assert_eq!(r.summary()["success"], false);
    Ok(())
}

#[test]
fn fuel_cannot_be_stacked_or_spent_at_a_distance() -> io::Result<()> {
    let m = hearth(|v| {
        v["survival"]["fuel_ticks"] = json!(1);
        v["survival"]["cold_from"] = json!(34);
    })?;
    let mut live = Live::new(&m)?;
    let t = live.step([Action::Tend; 4])?;
    assert!(
        t.frame
            .commands
            .iter()
            .all(|c| c.outcome == Outcome::NeedsShelter)
    );
    live.guide_to(34)?;
    let t = live.step([Action::Tend; 4])?.frame;
    assert!(t.commands[..2].iter().all(|c| c.outcome == Outcome::TooFar));
    assert_eq!(t.commands[3].outcome, Outcome::AlreadyLit);
    assert_eq!(t.after.supplies.timber, 1);
    assert_eq!(t.after.fire.unwrap().warmth, [3, 3, 4, 3]);
    let tend = [Action::Wait, Action::Wait, Action::Tend, Action::Wait];
    assert_eq!(live.step(tend)?.frame.after.supplies.timber, 0);
    assert_eq!(
        live.step(tend)?.frame.commands[0].outcome,
        Outcome::MissingTimber
    );
    Ok(())
}

#[test]
fn replay_checks_resources_boundaries_and_reuses_inputs() -> io::Result<()> {
    let m = hearth(|_| {})?;
    let mut play = Live::new(&m)?;
    play.guide_to(35)?;
    let prefix = play.capture()?;
    let take = Take::read(&serde_json::to_vec(&prefix)?)?;
    let mut resumed = take.resume()?;
    resumed.guide_to(m.ticks())?;
    play.guide_to(m.ticks())?;
    assert_eq!(play.capture()?, resumed.capture()?);
    for (pointer, value) in [
        ("/burn_until", json!(95)),
        ("/tended_by", json!(4)),
        ("/warmth/0", json!(1)),
        ("/exposed_at/1", json!(20)),
    ] {
        let mut invalid = prefix.clone();
        *invalid["checkpoint"]["state"]["fire"]
            .pointer_mut(pointer)
            .unwrap() = value;
        assert!(Take::read(&serde_json::to_vec(&invalid)?).is_err());
    }
    let all = Take::read(&serde_json::to_vec(&play.capture()?)?)?;
    for host in [Host::Player, Host::Dedicated] {
        assert_eq!(all.check_host(host, 33)?["replay"], play.summary()?);
    }
    let shorter = hearth(|v| v["survival"]["fuel_ticks"] = json!(30))?;
    let (changed, diff) = all.retake(&shorter)?;
    assert_eq!(diff["first_difference"]["tick"], 34);
    assert_eq!(
        changed.summary()?["input_sha256"],
        play.summary()?["input_sha256"]
    );
    assert_eq!(changed.summary()?["success"], false);
    Ok(())
}
