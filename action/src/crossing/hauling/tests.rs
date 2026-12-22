use super::*;
use Action::*;
use serde_json::{Value, json};

fn edit(change: impl FnOnce(&mut Value)) -> io::Result<Mission> {
    let mut doc: Value = serde_json::from_str(CEDAR)?;
    change(&mut doc);
    Mission::read(&serde_json::to_vec(&doc)?)
}

#[test]
fn legacy_inputs_and_plans_do_not_change() -> io::Result<()> {
    for (i, action) in [Wait, West, East, North, South, Fell, Build, Tend, Haul]
        .into_iter()
        .enumerate()
    {
        assert_eq!(action as usize, i);
        assert_eq!(Action::decode(i as u8)?, action);
    }
    assert!(Action::decode(9).is_err());
    assert_eq!(
        schema::take_schema()["properties"]["inputs"]["items"]["items"]["enum"],
        json!(Action::ALL)
    );
    for guide in [SAMPLE, HEARTH, FROSTBANK] {
        let mission = Mission::read(guide.as_bytes())?;
        let mut old = Live::new(&mission)?;
        assert!(old.view()?.hauling.is_none());
        let before = old.capture()?;
        assert!(!before.to_string().contains("hauling"));
        assert!(old.step([Wait, Wait, Haul, Wait]).is_err());
        assert_eq!(old.capture()?, before);
        let bad = json!({"take":before,"steps":[["haul",null,null,null]]});
        assert!(Take::extension(&serde_json::to_vec(&bad)?).is_err());
    }
    Ok(())
}

#[test]
fn hauling_requires_a_clear_depot_and_individual_presses() {
    for bad in [
        json!(null),
        json!([0, 0, 0]),
        json!({"depot":[0,0,0],"extra":true}),
        json!({"depot":[0,0,32000]}),
        json!({"depot":[11000,0,22528]}),
        json!({"depot":[-12000,0,31000]}),
        json!({"depot":[0,1,18000]}),
        json!({"depot":[i64::MAX,0,17500]}),
    ] {
        assert!(edit(|p| p["hauling"] = bad).is_err());
    }
    assert!(
        edit(|p| {
            p.as_object_mut().unwrap().remove("hauling");
        })
        .is_err()
    );
    assert!(edit(|p| p["orders"][4]["count"] = json!(2)).is_err());
    let depot = Hauling {
        depot: [-10000, 0, 12000],
    };
    assert!(depot.reaches([-10000 + REACH, 0, 12000]));
    assert!(!depot.reaches([-10000 + REACH, 0, 12001]));
}

#[test]
fn competing_carriers_take_whole_or_remaining_bundles_in_seat_order() -> io::Result<()> {
    let m = edit(|p| {
        p["timber"] = json!(5);
        for i in 1..4 {
            p["players"][i] = json!([0, 0, 25_000]);
        }
    })?;
    let mut game = Game::new(&m)?;
    let before = game.step([Wait, Haul, Wait, Wait])?;
    assert_eq!(before.commands[0].outcome, Outcome::NoLog);
    let row = game.step([Fell, Haul, Haul, Haul])?;
    assert_eq!(
        row.commands[1].outcome,
        Outcome::PickedUp {
            count: 4,
            at_log: 1
        }
    );
    assert_eq!(
        row.commands[2].outcome,
        Outcome::PickedUp {
            count: 1,
            at_log: 0
        }
    );
    assert_eq!(row.commands[3].outcome, Outcome::EmptyLog);
    assert_eq!(row.after.hauling.unwrap().carried, [0, 4, 1, 0]);
    assert_eq!(row.after.supplies.revision, 3);
    assert_eq!(row.after.supplies.timber, 0);
    let refused = game.step([Fell, Haul, Build, Haul])?;
    assert_eq!(refused.commands[0].outcome, Outcome::Claimed);
    assert_eq!(refused.commands[1].outcome, Outcome::TooFar);
    assert_eq!(refused.commands[2].outcome, Outcome::MissingTimber);
    assert_eq!(refused.after.supplies, row.after.supplies);
    assert_eq!(refused.after.hauling, row.after.hauling);
    assert_eq!(refused.after.terrain, row.after.terrain);
    Ok(())
}

#[test]
fn a_failed_fell_never_exposes_a_bundle() -> io::Result<()> {
    let m = edit(|p| p["players"][2] = json!([0, 0, 32768]))?;
    let mut game = Game::new(&m)?;
    let frame = game.step([Fell, Haul, Wait, Wait])?;
    assert_eq!(frame.commands[0].outcome, Outcome::Occupied);
    assert_eq!(frame.commands[1].outcome, Outcome::NoLog);
    assert_eq!(frame.after.hauling, Some(Freight::default()));
    assert_eq!(frame.after.supplies, Supplies::default());
    Ok(())
}

#[test]
fn cargo_survives_a_verified_pause_and_the_second_delivery_funds_the_build() -> io::Result<()> {
    let m = Mission::read(CEDAR.as_bytes())?;
    let mut play = Live::new(&m)?;
    play.guide_to(58)?;
    let prefix = play.capture()?;
    let take = Take::read(&serde_json::to_vec(&prefix)?)?;
    let snapshot = take.survey(58)?;
    assert_eq!(snapshot.state.hauling.unwrap().carried, [4, 0, 4, 0]);
    assert_eq!(snapshot.state.supplies.timber, 0);
    assert_eq!(snapshot.map.seats[0].deposit_in_range, Some(false));
    let mut corrupt = prefix.clone();
    corrupt["checkpoint"]["state"]["hauling"]["carried"][0] = json!(3);
    assert!(Take::read(&serde_json::to_vec(&corrupt)?).is_err());
    let mut resumed = take.resume()?;
    resumed.guide_to(86)?;
    assert_eq!(resumed.view()?.state.supplies.timber, 4);
    let handover = resumed.control([None; 4])?.frame;
    assert_eq!(
        handover.commands[0].outcome,
        Outcome::Deposited {
            count: 4,
            timber: 8
        }
    );
    assert!(matches!(
        handover.commands[1].outcome,
        Outcome::Committed { timber: 2, .. }
    ));
    resumed.guide_to(m.ticks())?;
    play.guide_to(m.ticks())?;
    assert_eq!(play.capture()?, resumed.capture()?);
    let expected = m.audit()?;
    assert_eq!(expected["success"], true);
    assert_eq!(expected["audit"]["first_arrival_boundary"], 240);
    assert_eq!(
        expected["trace_sha256"],
        "57435b54c4ca3609c9cd7e8d162c8aff89c224f8ab4dbe2c9e90a02b458b41dd"
    );
    assert_eq!(expected["state"]["supplies"]["revision"], 8);
    assert_eq!(expected["state"]["supplies"]["timber"], 0);
    assert_eq!(expected["state"]["hauling"], json!(Freight::default()));
    for host in [Host::Player, Host::Dedicated] {
        let mut live = take.resume()?;
        live.connect(host)?;
        live.guide_to(m.ticks())?;
        assert_eq!(live.capture()?, play.capture()?);
    }
    Ok(())
}

#[test]
fn building_one_turn_early_reports_the_unspent_load_and_failure() -> io::Result<()> {
    let missed = edit(|p| {
        for item in p["orders"].as_array_mut().unwrap() {
            if item["action"] == "build" {
                item["tick"] = json!(85);
            }
        }
    })?;
    let report = missed.audit()?;
    assert_eq!(report["success"], false);
    assert_eq!(report["state"]["supplies"]["timber"], 8);
    assert!(
        report["audit"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["seat"] == 2 && c["first_tick"] == 85 && c["result"] == "missing_timber")
    );
    assert_eq!(
        missed.survey(86)?.state.hauling.unwrap().carried,
        [4, 0, 0, 0]
    );
    assert_eq!(missed.survey(87)?.state.hauling.unwrap().carried, [0; 4]);
    Ok(())
}

#[test]
fn delivery_and_spending_in_one_turn_use_seat_order_for_the_exposure_record() -> io::Result<()> {
    let m = edit(|p| {
        p["players"][0] = json!([0, 0, 26000]);
        p["players"][2] = json!([0, 0, 26000]);
        p["players"][3] = json!([7400, 0, 24000]);
        p["hauling"]["depot"] = json!([0, 0, 26_000]);
        p["cost"] = json!(4);
        p["survival"]["warmth_max"] = json!(1);
        p["survival"]["cold_from"] = json!(3);
        p["orders"] = json!([
            {"tick":0,"seat":4,"action":"fell"},
            {"tick":1,"seat":1,"action":"haul"},
            {"tick":1,"seat":3,"action":"haul"},
            {"tick":2,"seat":1,"action":"haul"},
            {"tick":2,"seat":2,"action":"build"},
            {"tick":3,"seat":1,"action":"tend"},
            {"tick":3,"seat":3,"action":"haul"},
            {"tick":3,"seat":4,"action":"tend"}
        ]);
    })?;
    let mut live = Live::new(&m)?;
    live.guide_to(3)?;
    let row = live.control([None; 4])?;
    assert_eq!(row.frame.commands[0].outcome, Outcome::MissingTimber);
    assert_eq!(
        row.frame.commands[1].outcome,
        Outcome::Deposited {
            count: 4,
            timber: 4
        }
    );
    assert_eq!(
        row.frame.commands[2].outcome,
        Outcome::Tended {
            timber: 3,
            burn_until: 83
        }
    );
    let hits = &m.audit()?["audit"]["exposures"][0];
    assert_eq!(hits["tick"], 3);
    assert_eq!(hits["last_tend"]["seat"], 4);
    assert_eq!(hits["last_fuel"]["timber_before"], 4);
    assert_eq!(hits["timber"], 3);
    assert_eq!(hits["last_tend"]["timber_before"], 4);
    Ok(())
}

#[test]
fn without_fire_only_the_build_price_needs_to_be_delivered() -> io::Result<()> {
    let m = edit(|p| {
        p.as_object_mut().unwrap().remove("survival");
        p["timber"] = json!(u16::MAX);
        p["orders"]
            .as_array_mut()
            .unwrap()
            .retain(|a| a["action"] != "tend");
    })?;
    let report = m.audit()?;
    assert_eq!(report["success"], true);
    assert_eq!(report["state"]["supplies"]["timber"], 2);
    assert_eq!(report["state"]["hauling"]["at_log"], u16::MAX - 8);
    assert!(report["state"].get("fire").is_none());
    Ok(())
}
