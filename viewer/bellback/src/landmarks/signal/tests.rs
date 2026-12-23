use super::*;
use crate::{
    math::V,
    mesh::Mesh,
    wind::{Volume, Weather},
};

fn switch(on: Event) -> Signal {
    Signal {
        on,
        delay_ticks: 0,
        rise_ticks: 0,
    }
}

#[test]
fn a_signal_only_sees_an_input_after_the_corresponding_boundary() {
    let log = Progress {
        gear: Some(0),
        fire: Some(5),
        entered: Some(810),
        defeat: Some(1900),
        returned: Some(2000),
        delivered: Some(2250),
        frozen: Some(2398),
    };
    for (on, t) in [
        (Event::Forge, 0),
        (Event::Fire, 5),
        (Event::Entry, 810),
        (Event::Defeat, 1900),
        (Event::Return, 2000),
        (Event::Delivery, 2250),
        (Event::Freeze, 2398),
    ] {
        let signal = switch(on);
        assert_eq!(signal.sample(t, &log).phase, Phase::Pending);
        assert_eq!(signal.sample(t, &log).input, None);
        assert_eq!(signal.sample(t + 1, &log).phase, Phase::Active);
        assert_eq!(signal.sample(t + 1, &log).age, Some(0));
        assert_eq!(signal.sample(t + 2, &log).age, Some(1));
        assert_eq!(
            signal.sample(t + 2, &Progress::default()).phase,
            Phase::Pending
        );
    }
}

#[test]
fn mill_accelerates_without_an_angle_jump_or_frame_history() {
    let p = Progress {
        gear: Some(10),
        ..Default::default()
    };
    let spin = Signal {
        on: Event::Forge,
        delay_ticks: 5,
        rise_ticks: 40,
    };
    let at = |t| spin.sample(t, &p);
    assert_eq!(at(15).phase, Phase::Waiting);
    assert_eq!(at(16).phase, Phase::Rising);
    assert_eq!(at(16).amount, 0.);
    assert_eq!(at(36).amount, 0.5);
    assert_eq!(at(36).cycle_ticks, 3.75);
    assert_eq!(at(56).phase, Phase::Active);
    assert_eq!(at(56).cycle_ticks, 20.);
    assert!((at(56).cycle_ticks - at(55).cycle_ticks - 1.).abs() < 0.002);
    assert_eq!(at(57).cycle_ticks, 21.);
    assert_eq!(at(57).angle(), at(57 + PERIOD).angle());
    assert_eq!(at(12).cycle_ticks, 0.);
    let odd = Signal {
        rise_ticks: 599,
        ..spin
    };
    assert_eq!(odd.sample(615, &p).cycle_ticks, 299.5);
    assert_eq!(
        odd.sample(u32::MAX, &p).angle(),
        odd.sample(u32::MAX - PERIOD, &p).angle()
    );
}

fn mark() -> Landmark {
    serde_json::from_value(json!({
        "id":"watch", "land_seed":18,"at":[2,8],"form":"lighthouse","yaw_degrees":65,
        "signal":{"on":"fire","delay_ticks":7,"rise_ticks":20}
    }))
    .unwrap()
}

#[test]
fn unknown_events_extra_keys_and_excessive_delays_fail_closed() {
    let mut item = mark();
    item.signal = Some(Signal {
        on: Event::Entry,
        delay_ticks: 3600,
        rise_ticks: 600,
    });
    Landmark::check_all(std::slice::from_ref(&item), true).unwrap();
    for (delay_ticks, rise_ticks) in [(3601, 0), (0, 601)] {
        item.signal = Some(Signal {
            on: Event::Entry,
            delay_ticks,
            rise_ticks,
        });
        assert!(Landmark::check_all(std::slice::from_ref(&item), true).is_err());
    }
    for data in [
        json!({"on":"fire","other":true}),
        json!({"on":"forged"}),
        json!({"delay_ticks":0}),
        json!({"on":"return","rise_ticks":-1}),
    ] {
        assert!(serde_json::from_value::<Signal>(data).is_err());
    }
}

#[test]
fn lanterns_do_not_retain_light_or_emitters_when_seeking_back() {
    let light = mark();
    let mut wind = Volume::default();
    wind.refresh_tick(Weather::read("breeze").unwrap(), 18, V::default(), &[]);
    let p = Progress {
        fire: Some(10),
        ..Default::default()
    };
    let frame = |t, cap| {
        let mut m = Mesh::default();
        light.animate(&mut m, V::default(), t, &p, &wind, cap);
        assert!(m.count() < 4096);
        m
    };
    let waiting = frame(17, 36);
    assert!(waiting.lights.is_empty());
    assert_eq!(waiting.data, frame(17, 0).data);
    let halfway = frame(28, 36);
    assert!(!halfway.lights.is_empty());
    assert!(frame(28, 0).count() < halfway.count());
    let full = frame(38, 200);
    assert_eq!(halfway.lights[0].intensity * 2., full.lights[0].intensity);
    assert_eq!(full.data, frame(38, 36).data);
    assert_eq!(frame(114, 36).data, frame(114, 0).data);
    assert_eq!(waiting.data, frame(17, 36).data);
    assert_eq!(light.signal_report(18, &p).unwrap()["start_boundary"], 18);
    assert_eq!(
        light.signal_report(17, &p).unwrap()["age_ticks"],
        Value::Null
    );
}
