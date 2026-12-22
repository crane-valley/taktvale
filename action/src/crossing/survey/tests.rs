use super::*;
use crate::crossing::{FROSTBANK, HEARTH, MAX_TICKS, SAMPLE};
use serde_json::json;

fn edited(plan: &str, edit: impl FnOnce(&mut Value)) -> Mission {
    let mut p: Value = serde_json::from_str(plan).unwrap();
    edit(&mut p);
    Mission::read(&serde_json::to_vec(&p).unwrap()).unwrap()
}

#[test]
fn tracks_reconstruct_every_accepted_position_and_identity() {
    for input in [SAMPLE, HEARTH, FROSTBANK] {
        let m = Mission::read(input.as_bytes()).unwrap();
        let mut live = Live::new(&m).unwrap();
        let survey = m.survey(m.ticks()).unwrap();
        let map = &survey.map;
        let position = |track: &[Fix], boundary| {
            track[track.partition_point(|p| p.boundary <= boundary) - 1].feet
        };
        for boundary in 0..=m.ticks() {
            live.guide_to(boundary).unwrap();
            let state = live.view().unwrap().state;
            assert_eq!(position(&map.fox, boundary), state.creature);
            for (i, seat) in map.seats.iter().enumerate() {
                assert_eq!(position(&seat.track, boundary), state.players[i]);
            }
        }
        for track in map.seats.iter().map(|s| &s.track).chain([&map.fox]) {
            assert_eq!(track[0].boundary, 0);
            assert!(track.windows(2).all(|pair| pair[0].boundary < pair[1].boundary && pair[0].feet != pair[1].feet));
        }
        let mut report = survey.into_report().unwrap();
        let map = report.as_object_mut().unwrap().remove("survey").unwrap();
        assert_eq!(report, live.summary().unwrap());
        let audit = m.audit().unwrap();
        assert_eq!(
            map["first_arrival_boundary"],
            audit["audit"]["first_arrival_boundary"]
        );
        assert_eq!(map["unmet"], audit["audit"]["unmet"]);
        assert!(map["first_too_late"].is_null());
        assert_eq!(map["minimum_moves"], 0);
    }
}

#[test]
fn take_boundaries_never_use_unrecorded_inputs_or_future_events() {
    let m = Mission::read(FROSTBANK.as_bytes()).unwrap();
    let mut live = Live::new(&m).unwrap();
    live.step([Action::North; 4]).unwrap();
    let one = live.summary().unwrap();
    for _ in 1..20 {
        live.step([Action::Wait; 4]).unwrap();
    }
    let take = Take::read(&serde_json::to_vec(&live.capture().unwrap()).unwrap()).unwrap();
    let early = take.survey(1).unwrap();
    assert_eq!(early.map.available, 20);
    assert_eq!(early.map.end, 186);
    assert_eq!(early.map.turns_left, 185);
    assert_eq!(early.map.source, "take");
    assert_eq!(early.summary, one);
    assert_eq!(take.survey(0).unwrap().map.fox.len(), 1);
    let last = take.survey(20).unwrap();
    assert_eq!(last.summary, live.summary().unwrap());
    assert_ne!(last.state.players, m.survey(20).unwrap().state.players);
    assert!(last.state.supplies.felled_by.is_none());
    assert!(take.survey(21).is_err());
    assert!(m.survey(u32::MAX).is_err());
}

#[test]
fn earliest_deadline_loss_includes_a_stationary_boundary() {
    for (ticks, boundary) in [(96, 0), (97, 1)] {
        let m = edited(FROSTBANK, |p| {
            p["ticks"] = json!(ticks);
            p["orders"] = json!([]);
        });
        let initial = m.survey(0).unwrap();
        assert_eq!(initial.map.minimum_moves, 97);
        assert_eq!(initial.map.first_too_late.is_some(), boundary == 0);
        let late = m.survey(ticks).unwrap().map.first_too_late.unwrap();
        assert_eq!(late.at.boundary, boundary);
        assert_eq!(late.at.feet, m.plan.start);
        assert_eq!((late.minimum_moves, late.turns_left), (97, 96));
        assert_eq!(
            m.audit().unwrap()["audit"]["travel"]["first_too_late_boundary"],
            boundary
        );
    }
}

#[test]
fn recovered_heat_does_not_relocate_initial_exposure() {
    let m = edited(FROSTBANK, |p| {
        p["orders"][7]["tick"] = json!(135);
        p["orders"]
            .as_array_mut()
            .unwrap()
            .push(json!({"seat": 2,"tick": 136,"action":"north"}));
    });
    let first = m.survey(135).unwrap();
    let last = m.survey(m.ticks()).unwrap();
    assert_eq!(first.map.lit, Some(false));
    assert_eq!(last.map.lit, Some(true));
    assert_ne!(first.state.players[1], last.state.players[1]);
    for (i, seat) in last.map.seats.iter().enumerate() {
        assert_eq!(
            seat.first_exposure,
            Some(Fix {
                boundary: 135,
                feet: first.state.players[i]
            })
        );
        assert_eq!(seat.inside_heat_radius, Some(true));
    }
    assert_eq!(last.map.unmet, ["warmth"]);
    assert_eq!(last.state.fire.unwrap().warmth, [4; 4]);
}

#[test]
fn reach_and_heat_are_independent_of_light_and_available_resources() {
    let m = edited(FROSTBANK, |p| {
        p["survival"]["radius"] = json!(METRE);
        p["players"][0] = json!([1024 - REACH, 0, 24576]);
        p["players"][1] = json!([1024 - REACH, 0, 24577]);
    });
    let at = m.survey(0).unwrap();
    assert_eq!(at.map.lit, Some(false));
    assert_eq!(at.map.seats[0].tend_in_range, Some(true));
    assert_eq!(at.map.seats[0].inside_heat_radius, Some(false));
    assert_eq!(at.map.seats[1].tend_in_range, Some(false));
    let plain = Mission::read(SAMPLE.as_bytes()).unwrap().survey(0).unwrap();
    assert!(
        plain
            .map
            .seats
            .iter()
            .all(|s| s.inside_heat_radius.is_none() && s.tend_in_range.is_none())
    );
    assert!(plain.map.seats[0].fell_in_range);
    assert!(plain.map.seats[2].build_in_range);
    assert_eq!(plain.map.lit, None);
}

#[test]
fn maximum_wait_plan_only_records_the_spawn_for_each_player() {
    let m = edited(SAMPLE, |p| {
        p["ticks"] = json!(MAX_TICKS);
        p["orders"] = json!([]);
    });
    let survey = m.survey(MAX_TICKS).unwrap();
    assert!(survey.map.seats.iter().all(|s| s.track.len() == 1));
    assert!(survey.map.fox.len() < MAX_TICKS as usize);
}
