//! Spatial evidence from a bounded prefix of the authoritative crossing.
use super::{
    Action, Hauling, Live, Mission, REACH, State, Survival, Take, audit::moves, close, survival,
};
use crate::{
    navigation::TILE_SIZE,
    party::invalid,
    space3::{MAX_GROUNDED_TRAVEL, METRE, Point, Solid},
};
use serde::Serialize;
use serde_json::Value;
use std::io;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Fix {
    pub boundary: u32,
    pub feet: Point,
}

#[derive(Debug, Serialize)]
pub struct Deadline {
    pub at: Fix,
    pub turns_left: u32,
    pub minimum_moves: u64,
}

#[derive(Debug, Serialize)]
pub struct Seat {
    pub seat: u8,
    pub track: Vec<Fix>,
    pub fell_in_range: bool,
    pub build_in_range: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pickup_in_range: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deposit_in_range: Option<bool>,
    pub tend_in_range: Option<bool>,
    pub inside_heat_radius: Option<bool>,
    pub first_exposure: Option<Fix>,
}

#[derive(Debug, Serialize)]
pub struct Map {
    pub version: u8,
    pub source: &'static str,
    pub boundary: u32,
    pub available: u32,
    pub end: u32,
    pub units_per_metre: i64,
    pub tile_size: i64,
    pub reach: i64,
    pub floor: Solid,
    pub tree: Solid,
    pub log: Solid,
    pub shelter: Solid,
    pub harvest: u16,
    pub cost: u16,
    pub survival: Option<Survival>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hauling: Option<Hauling>,
    pub lit: Option<bool>,
    pub seats: [Seat; 4],
    pub fox: Vec<Fix>,
    pub goal: Point,
    pub max_step: i64,
    pub minimum_moves: u64,
    pub turns_left: u32,
    pub first_too_late: Option<Deadline>,
    pub first_arrival_boundary: Option<u32>,
    pub unmet: Vec<&'static str>,
}

pub struct Survey {
    pub state: State,
    pub map: Map,
    pub summary: Value,
}

impl Survey {
    /// Keep the replay's original state, input and trace identities at the root.
    pub fn into_report(mut self) -> io::Result<Value> {
        self.summary["survey"] = serde_json::to_value(self.map)?;
        Ok(self.summary)
    }
}

impl Mission {
    pub fn survey(&self, boundary: u32) -> io::Result<Survey> {
        survey(self, &self.turns, boundary, "plan")
    }
}

impl Take {
    pub fn survey(&self, boundary: u32) -> io::Result<Survey> {
        survey(self.mission(), self.inputs(), boundary, "take")
    }
}

fn mark(track: &mut Vec<Fix>, at: Fix) {
    if track.last().is_none_or(|p| p.feet != at.feet) {
        track.push(at);
    }
}

fn survey(
    mission: &Mission,
    rows: &[[Action; 4]],
    boundary: u32,
    source: &'static str,
) -> io::Result<Survey> {
    let prefix = rows
        .get(..boundary as usize)
        .ok_or_else(|| invalid("Survey exceeds available turns"))?;
    let plan = &mission.plan;
    let end = mission.ticks();
    let mut live = Live::new(mission)?;
    let mut state = live.view()?.state;
    let mut fox = Vec::new();
    let mut tracks: [_; 4] = std::array::from_fn(|_| Vec::new());
    let mut exposures = [None; 4];
    let mut first_arrival_boundary = None;
    let mut first_too_late = None;
    // Boundary zero can already be at the goal or too far from it.
    for turn in std::iter::once(None).chain(prefix.iter().map(Some)) {
        if let Some(&actions) = turn {
            state = live.step(actions)?.frame.after;
        }
        let fix = |feet| Fix {
            boundary: state.tick,
            feet,
        };
        mark(&mut fox, fix(state.creature));
        for (i, track) in tracks.iter_mut().enumerate() {
            let at = fix(state.players[i]);
            mark(track, at);
            if state.fire.is_some_and(|f| f.exposed_at[i].is_some()) {
                exposures[i].get_or_insert(at);
            }
        }
        if state.arrived {
            first_arrival_boundary.get_or_insert(state.tick);
        }
        let minimum_moves = moves(state.creature, plan.goal);
        let turns_left = end - state.tick;
        if minimum_moves > u64::from(turns_left) {
            first_too_late.get_or_insert(Deadline {
                at: fix(state.creature),
                turns_left,
                minimum_moves,
            });
        }
    }
    let seats = std::array::from_fn(|i| {
        let feet = state.players[i];
        Seat {
            seat: i as u8 + 1,
            track: std::mem::take(&mut tracks[i]),
            fell_in_range: close(feet, plan.tree),
            build_in_range: close(feet, plan.shelter),
            pickup_in_range: plan.hauling.map(|_| close(feet, plan.log)),
            deposit_in_range: plan.hauling.map(|rule| rule.reaches(feet)),
            tend_in_range: plan
                .survival
                .map(|s| survival::within(feet, s.hearth, REACH)),
            inside_heat_radius: plan
                .survival
                .map(|s| survival::within(feet, s.hearth, s.radius)),
            first_exposure: exposures[i],
        }
    });
    let map = Map {
        version: 1,
        source,
        boundary,
        available: rows.len() as u32,
        end,
        units_per_metre: METRE,
        tile_size: TILE_SIZE,
        reach: REACH,
        floor: mission.floor,
        tree: plan.tree,
        log: plan.log,
        shelter: plan.shelter,
        harvest: plan.timber,
        cost: plan.cost,
        survival: plan.survival,
        hauling: plan.hauling,
        lit: state.fire.map(|f| f.lit(boundary)),
        seats,
        fox,
        goal: plan.goal,
        max_step: MAX_GROUNDED_TRAVEL,
        minimum_moves: moves(state.creature, plan.goal),
        turns_left: end - boundary,
        first_too_late,
        first_arrival_boundary,
        unmet: state.unmet_goals().collect(),
    };
    Ok(Survey {
        state,
        map,
        summary: live.summary()?,
    })
}
