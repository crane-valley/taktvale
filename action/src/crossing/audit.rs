//! Trace goal failures without retaining every frame or guessing causality.
use super::{Action, Decision, Frame, Intent, Live, Mission, Outcome, Take, survival};
use crate::space3::{MAX_GROUNDED_TRAVEL, Point};
use serde::Serialize;
use serde_json::{Value, json};
use std::io;

#[cfg(test)]
mod tests;

impl Mission {
    /// Follow only the authored schedule, through the end of the plan.
    pub fn audit(&self) -> io::Result<Value> {
        review(self, &self.turns, "plan")
    }
}

impl Take {
    /// Inspect the recorded prefix. Never fill missing rows from the guide.
    pub fn audit(&self) -> io::Result<Value> {
        review(self.mission(), self.inputs(), "take")
    }
}

#[derive(Serialize)]
struct Group {
    seat: u8,
    action: Action,
    result: &'static str,
    count: u32,
    first_tick: u32,
    last_tick: u32,
}

#[derive(Default)]
struct History {
    groups: Vec<Group>,
    last_route_issue: Option<Value>,
    last_tend: Option<Value>,
    last_fuel: Option<Value>,
    exposures: Vec<Value>,
    arrival: Option<u32>,
    too_late: Option<u32>,
}

pub(super) fn label(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Travel { contact: Some(_) } => "contact",
        Outcome::Travel { contact: None } => "travel",
        Outcome::Boundary => "boundary",
        Outcome::TooFar => "too_far",
        Outcome::Claimed => "claimed",
        Outcome::MissingTimber => "missing_timber",
        Outcome::NoLog => "no_log",
        Outcome::EmptyLog => "empty_log",
        Outcome::PickedUp { .. } => "picked_up",
        Outcome::Deposited { .. } => "deposited",
        Outcome::Occupied => "occupied",
        Outcome::NeedsShelter => "needs_shelter",
        Outcome::AlreadyLit => "already_lit",
        Outcome::Tended { .. } => "tended",
        Outcome::Committed { .. } => "committed",
    }
}

// A turn moves along a single axis. Even a direct route must round
// each axis separately. Searches and obstacles can only add turns.
pub(super) fn moves(feet: Point, goal: Point) -> u64 {
    [0, 2]
        .into_iter()
        .map(|i| {
            feet[i]
                .abs_diff(goal[i])
                .div_ceil(MAX_GROUNDED_TRAVEL as u64)
        })
        .sum()
}

impl History {
    fn progress(&mut self, mission: &Mission, state: &super::State) {
        if state.arrived {
            self.arrival.get_or_insert(state.tick);
        }
        if moves(state.creature, mission.plan.goal) > u64::from(mission.ticks() - state.tick) {
            self.too_late.get_or_insert(state.tick);
        }
    }
    fn command(&mut self, tick: u32, intent: &Intent, before: u16) {
        let Intent {
            seat,
            action,
            ref outcome,
        } = *intent;
        let result = label(outcome);
        // One group per seat, action and outcome class, even for thousands
        // of repeated collisions. Inspect a turn for the full contact.
        if let Some(g) = self
            .groups
            .iter_mut()
            .find(|g| g.seat == seat && g.action == action && g.result == result)
        {
            g.count += 1;
            g.last_tick = tick;
        } else {
            self.groups.push(Group {
                seat,
                action,
                result,
                count: 1,
                first_tick: tick,
                last_tick: tick,
            });
        }
        if action == Action::Tend {
            let attempt = json!({"seat":seat,"tick":tick,"result":result,"timber_before":before});
            if matches!(outcome, Outcome::Tended { .. }) {
                self.last_fuel = Some(attempt.clone());
            }
            self.last_tend = Some(attempt);
        }
    }

    fn observe(&mut self, mission: &Mission, frame: &Frame, mut timber: u16) {
        let tick = frame.tick;
        for command in &frame.commands {
            self.command(tick, command, timber);
            // A later seat on the same turn sees the earlier seat's edit.
            if let Outcome::Committed { timber: left, .. }
            | Outcome::Deposited { timber: left, .. }
            | Outcome::Tended { timber: left, .. } = command.outcome
            {
                timber = left;
            }
        }
        let state = &frame.after;
        self.progress(mission, state);
        if matches!(frame.ai, Decision::Limited { .. } | Decision::Unreachable) {
            self.last_route_issue = Some(json!({"tick":tick,"outcome":frame.ai}));
        }
        if let (Some(rule), Some(fire)) = (mission.survival(), state.fire) {
            for (i, first) in fire.exposed_at.into_iter().enumerate() {
                if first == Some(tick) {
                    let at = state.players[i];
                    self.exposures.push(json!({
                        "tick":tick,"boundary":state.tick,"seat":i+1,"feet":at,
                        "in_radius":survival::within(at,rule.hearth,rule.radius),
                        "lit":fire.lit(tick),"burn_until":fire.burn_until,
                        "timber":state.supplies.timber,
                        "last_tend":self.last_tend,"last_fuel":self.last_fuel,
                    }));
                }
            }
        }
    }
}

fn review(mission: &Mission, rows: &[[Action; 4]], source: &str) -> io::Result<Value> {
    let mut live = Live::new(mission)?;
    let mut state = live.view()?.state;
    let mut history = History::default();
    history.progress(mission, &state);
    for &row in rows {
        let turn = live.step(row)?;
        history.observe(mission, &turn.frame, state.supplies.timber);
        state = turn.frame.after;
    }
    let remaining_xz = [0, 2].map(|i| mission.plan.goal[i] - state.creature[i]);
    let mut report = live.summary()?;
    report["audit"] = json!({
        "version":1,"source":source,"end":mission.ticks(),"checked":state.tick,
        "unmet":state.unmet_goals().collect::<Vec<_>>(),"first_arrival_boundary":history.arrival,
        "travel":{
            "goal":mission.plan.goal,
            "remaining_xz":remaining_xz,
            "max_step":MAX_GROUNDED_TRAVEL,
            "minimum_moves":moves(state.creature,mission.plan.goal),
            "turns_left":mission.ticks()-state.tick,
            "first_too_late_boundary":history.too_late
        },
        "last_route_issue":history.last_route_issue,"commands":history.groups,
        "exposures":history.exposures,
    });
    Ok(report)
}
