//! Locate a photographed boundary in the accepted input prefix.
use crate::{
    input,
    scene::{Camera, Focus},
    session::Source,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Opening,
    Fell,
    Pickup,
    Deposit,
    Build,
    Light,
    Arrival,
    Rejected,
    Exposure,
    TooLate,
    Problem,
    Closing,
}
use Event::*;

#[derive(Serialize, Debug)]
pub struct Mark {
    pub boundary: u32,
    pub seat: Option<u8>,
    pub reason: Option<String>,
}
pub type Marks = BTreeMap<Event, Mark>;

fn boundary(v: &Value) -> Result<u32> {
    Ok(v.as_u64().context("Missing event boundary")?.try_into()?)
}

fn seat(v: &Value) -> Result<u8> {
    let id = boundary(v)?;
    ensure!((1..=4).contains(&id), "Invalid event seat");
    Ok(id as u8)
}

pub fn locate(audit: &Value, problem: &Value, limit: u32) -> Result<Marks> {
    let mut marks = Marks::new();
    let mut record = |event, at, seat, reason: Option<&str>| -> Result<()> {
        ensure!(at <= limit, "Event beyond the available input");
        if marks.get(&event).is_none_or(|old| old.boundary > at) {
            marks.insert(
                event,
                Mark {
                    boundary: at,
                    seat,
                    reason: reason.map(String::from),
                },
            );
        }
        Ok(())
    };
    record(Opening, 0, None, None)?;
    record(Closing, limit, None, None)?;
    for cmd in audit["commands"].as_array().context("Missing commands")? {
        let action = cmd["action"].as_str().context("Missing action")?;
        let outcome = cmd["result"].as_str().context("Missing command result")?;
        let event = match (action, outcome) {
            ("fell", "committed") => Fell,
            ("build", "committed") => Build,
            ("haul", "picked_up") => Pickup,
            ("haul", "deposited") => Deposit,
            ("tend", "tended") => Light,
            ("fell" | "build" | "haul" | "tend", _) => Rejected,
            _ => continue,
        };
        // Command ticks index inputs. A boundary includes that turn only after the step.
        let at = boundary(&cmd["first_tick"])?
            .checked_add(1)
            .context("Invalid command tick")?;
        record(
            event,
            at,
            Some(seat(&cmd["seat"])?),
            (event == Rejected).then_some(outcome),
        )?;
    }
    for (event, value) in [
        (Arrival, &audit["first_arrival_boundary"]),
        (TooLate, &audit["travel"]["first_too_late_boundary"]),
    ] {
        if !value.is_null() {
            record(event, boundary(value)?, None, None)?;
        }
    }
    for loss in audit["exposures"]
        .as_array()
        .context("Missing exposure history")?
    {
        record(
            Exposure,
            boundary(&loss["boundary"])?,
            Some(seat(&loss["seat"])?),
            None,
        )?;
    }
    if !problem.is_null() {
        record(
            Problem,
            boundary(&problem["boundary"])?,
            problem.get("seat").map(seat).transpose()?,
            problem["code"].as_str(),
        )?;
    }
    Ok(marks)
}

fn title(event: Event) -> &'static str {
    match event {
        Opening => "The clearing",
        Fell => "Tree down",
        Pickup => "Collect the timber",
        Deposit => "First delivery",
        Build => "Shelter raised",
        Light => "The fire catches",
        Arrival => "Fox at the trailhead",
        Rejected => "Action refused",
        Exposure => "First cold injury",
        TooLate => "Beyond reach",
        Problem => "Assignment stopped",
        Closing => "Last recorded turn",
    }
}

fn suggested(event: Event, seat: Option<u8>, base: Camera) -> Camera {
    let subject = match seat {
        Some(1) => Focus::Seat1,
        Some(2) => Focus::Seat2,
        Some(3) => Focus::Seat3,
        Some(4) => Focus::Seat4,
        _ => base.focus,
    };
    let (focus, distance, yaw, elevation, up) = match event {
        Arrival | TooLate => (Focus::Fox, 3.6, 118., 18., 0.44),
        Light => (Focus::Hearth, 5.3, 144., 23., 0.56),
        Build => {
            return Camera {
                focus: Focus::Shelter,
                target_offset: [0.58, -0.17, -0.48],
                azimuth: 142.,
                elevation: 22.,
                distance: 8.7,
                vertical_fov: 39.,
            };
        }
        Fell => (subject, 3.7, -18., 19., 0.47),
        Pickup | Deposit | Exposure | Rejected | Problem => (subject, 4.4, 146., 29., 0.48),
        Opening | Closing => return base,
    };
    Camera {
        focus,
        target_offset: [0., up, 0.],
        azimuth: yaw,
        elevation,
        distance,
        vertical_fov: 42.,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    version: u8,
    shots: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    title: String,
    on: Option<Event>,
    tick: Option<u32>,
    #[serde(default)]
    offset: i32,
    camera: Option<Camera>,
}

#[derive(Serialize)]
pub struct Shot {
    pub title: String,
    pub on: Option<Event>,
    pub tick: u32,
    pub camera: Camera,
}

pub fn plan(
    source: &Source,
    base: Camera,
    marks: &Marks,
    path: Option<&Path>,
) -> Result<Vec<Shot>> {
    let mut shots = Vec::new();
    if let Some(path) = path {
        let bytes = input(path, 16 << 10)?;
        let raw: Value = serde_json::from_slice(&bytes)?;
        let list: List = serde_json::from_slice(&bytes)?;
        ensure!(
            raw.is_object() && list.version == 1 && (1..=12).contains(&list.shots.len()),
            "Expected version 1 and 1 to 12 shots"
        );
        for (i, s) in list.shots.into_iter().enumerate() {
            let obj = raw["shots"][i]
                .as_object()
                .context("Expected a named shot")?;
            ensure!(
                !obj.values().any(Value::is_null)
                    && obj.get("on").is_none_or(Value::is_string)
                    && obj
                        .get("camera")
                        .is_none_or(|c| c.is_object() && c["focus"].is_string()),
                "Use names and omit unused fields at shot {i}"
            );
            ensure!(
                !s.title.is_empty()
                    && s.title.len() <= 96
                    && s.title.trim() == s.title
                    && !s.title.contains(char::is_control),
                "Expected a short title at shot {i}"
            );
            let (tick, camera) = match (s.on, s.tick) {
                (Some(event), None) => {
                    let marker = marks
                        .get(&event)
                        .with_context(|| format!("Shot {i} requires a missing event {event:?}"))?;
                    let tick = marker
                        .boundary
                        .checked_add_signed(s.offset)
                        .context("Shot outside the timeline")?;
                    (tick, suggested(event, marker.seat, base))
                }
                (None, Some(t)) if !obj.contains_key("offset") => (t, base),
                _ => anyhow::bail!("Use either on with optional offset or tick at shot {i}"),
            };
            shots.push(Shot {
                title: s.title,
                on: s.on,
                tick,
                camera: s.camera.unwrap_or(camera),
            });
        }
    } else {
        for (&event, m) in marks {
            if event == Closing && m.boundary == 0 {
                continue;
            }
            shots.push(Shot {
                title: title(event).into(),
                on: Some(event),
                tick: m.boundary,
                camera: suggested(event, m.seat, base),
            });
        }
    }
    // Chronological playback allows all shots to share one forward session.
    shots.sort_by_key(|s| s.tick);
    for s in &shots {
        ensure!(s.tick <= source.limit(), "Shot exceeds the available input");
        s.camera.validate()?;
        s.camera.validate_target(source.mission())?;
    }
    Ok(shots)
}
