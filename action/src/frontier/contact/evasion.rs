//! Search one recorded hit without rescripting the other three lanes.
use super::*;
use std::cmp::Reverse;

/// Each policy replaces the proposed button with a dodge. Additional
/// changes affect attack buttons only, leaving all movement untouched.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Policy {
    Press,
    Lighten {
        start_input: u32,
    },
    LightOnce {
        start_input: u32,
        release_input: u32,
    },
    HoldFire {
        start_input: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Plan {
    pub input: u32,
    pub policy: Policy,
}

impl Plan {
    fn start(self) -> u32 {
        match self.policy {
            Policy::Press => self.input,
            Policy::Lighten { start_input }
            | Policy::LightOnce { start_input, .. }
            | Policy::HoldFire { start_input } => start_input,
        }
    }

    fn apply(self, t: u32, button: &mut Button) {
        if t == self.input {
            *button = Button::Dodge;
        } else if (self.start()..self.input).contains(&t) {
            match self.policy {
                Policy::Lighten { start_input } | Policy::LightOnce { start_input, .. }
                    if t == start_input =>
                {
                    *button = Button::Light
                }
                Policy::LightOnce { release_input, .. }
                    if t >= release_input && matches!(button, Button::Light | Button::Heavy) =>
                {
                    *button = Button::Wait
                }
                Policy::HoldFire { .. } if matches!(button, Button::Light | Button::Heavy) => {
                    *button = Button::Wait;
                }
                _ => (),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Blocked,
    ChangedContact,
    OtherDamage,
    Truncated,
    Evaded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Trial {
    pub plan: Plan,
    pub edits: u32,
    pub attempt: Option<Attempt>,
    pub at_contact: Option<Decision>,
    pub first_damage_input: Option<u32>,
    pub observed_until_exclusive: u32,
    pub outcome: Outcome,
}

impl Trial {
    fn key(self) -> (u32, u8, Reverse<u32>) {
        let priority = match self.plan.policy {
            Policy::Press => 0,
            Policy::Lighten { .. } => 1,
            Policy::LightOnce { .. } => 2,
            Policy::HoldFire { .. } => 3,
        };
        (self.edits, priority, Reverse(self.plan.input))
    }
}

#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Change {
    pub input: u32,
    pub before: Button,
    pub after: Button,
}

#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Evasion {
    pub version: u8,
    pub boundary: u32,
    pub slot: u8,
    pub original: Contact,
    pub original_end: u32,
    pub original_trace: String,
    pub recorded_until_exclusive: u32,
    pub trials: Vec<Trial>,
    pub selected: Option<usize>,
    pub changes: Vec<Change>,
    pub save: Option<Save>,
}

struct Search<'a> {
    source: &'a Save,
    slot: usize,
    target: Contact,
    boundary: u32,
    base: u32,
    end: u32,
    prefix: hunt::Hunt,
}

fn orders(commands: Commands) -> hunt::Orders {
    hunt::Orders {
        online: [true; PLAYERS],
        commands: commands.map(Input::to_fight),
    }
}

impl Search<'_> {
    fn probe(&self, plan: Plan) -> Result<Trial> {
        let mut fight = self.prefix.clone();
        let mut history = History::default();
        let mut edits = 0;
        let mut at_contact = None;
        let mut first_damage_input = None;
        let focus = self.boundary - 1;
        let slot = self.slot as u8;
        let mut observed_until = self.base;
        for t in self.base..self.end {
            let before = *fight.state();
            if before.boss.hp == 0 {
                break;
            }
            let mut commands = self.source.at(t)?;
            let button = &mut commands[self.slot].button;
            let original = *button;
            plan.apply(t, button);
            edits += u32::from(*button != original);
            let events = if t == focus {
                let (e, checks) = fight.inspect(orders(commands)).map_err(|e| e.code())?;
                at_contact = checks
                    .iter()
                    .find(|c| c.candidate == self.target.check.candidate)
                    .map(|c| c.result);
                e
            } else {
                fight.step(orders(commands)).map_err(|e| e.code())?
            };
            if t == plan.input {
                history.observe(t, commands, &fight, &before, &events)?;
            }
            if t >= plan.start() && events.strikes.iter().any(|h| h.target == slot) {
                first_damage_input.get_or_insert(t);
            }
            observed_until = t + 1;
        }
        let attempt = history.attempts[self.slot];
        let outcome = match attempt {
            Some(request) if !request.accepted => Outcome::Blocked,
            None => Outcome::ChangedContact,
            _ if at_contact != Some(Decision::Dodged) => Outcome::ChangedContact,
            _ if first_damage_input.is_some() => Outcome::OtherDamage,
            _ if observed_until != self.target.window.close_exclusive => Outcome::Truncated,
            _ => Outcome::Evaded,
        };
        Ok(Trial {
            plan,
            edits,
            attempt,
            at_contact,
            first_damage_input,
            observed_until_exclusive: observed_until,
            outcome,
        })
    }

    // Validate the chosen branch through the ordinary expedition journal,
    // including its event trace and the active window after the recorded hit.
    fn materialize(&self, trial: Trial) -> Result<(Save, Vec<Change>)> {
        let mut journal = Journal::new(self.source.mission.clone())?;
        let mut changes = Vec::new();
        let mut fight = self.prefix.clone();
        for t in 0..self.end {
            let mut commands = self.source.at(t)?;
            let before = commands[self.slot].button;
            trial.plan.apply(t, &mut commands[self.slot].button);
            let after = commands[self.slot].button;
            if before != after {
                changes.push(Change {
                    input: t,
                    before,
                    after,
                });
            }
            let e = journal.step(commands)?;
            if t >= self.base {
                let expected = fight.step(orders(commands)).map_err(|e| e.code())?;
                if e.combat.as_ref() != Some(&expected)
                    || journal.game().hunt().state() != fight.state()
                {
                    return Err("evasion_diverged");
                }
            }
        }
        let result = journal.save();
        if changes.len() != trial.edits as usize
            || result.tick != self.target.window.close_exclusive
        {
            return Err("evasion_diverged");
        }
        let checked = result.explain(self.boundary, false)?;
        if !checked.contacts.iter().any(|c| {
            c.check.candidate == self.target.check.candidate && c.check.result == Decision::Dodged
        }) || checked.defence[self.slot].last_accepted_input != Some(trial.plan.input)
        {
            return Err("evasion_diverged");
        }
        Ok((result, changes))
    }
}

impl Save {
    /// Try each input whose protection could cover this impact. Return only
    /// verified prefixes ending at the close of the original attack window.
    pub fn evade(&self, boundary: u32, slot: u8) -> Result<Evasion> {
        let index = usize::from(slot);
        if index >= PLAYERS {
            return Err("invalid_slot");
        }
        let report = self.explain(boundary, false)?;
        let target = report
            .contacts
            .into_iter()
            .find(|c| {
                c.check.candidate.attacker == ADVERSARY
                    && c.check.candidate.target == slot
                    && c.check.result == Decision::Hit
            })
            .ok_or("not_a_received_hit")?;
        let entry = report.input - report.fight_tick;
        let first = entry.max(boundary.saturating_sub(hunt::DODGE_TICKS));
        let mut prefix = self.mission.encounter()?;
        let longest = prefix
            .weapon(false)
            .duration()
            .max(prefix.weapon(true).duration());
        let base = entry.max(first.saturating_sub(longest));
        for t in entry..base {
            prefix.step(orders(self.at(t)?)).map_err(|e| e.code())?;
        }
        let end = self.tick.min(target.window.close_exclusive);
        let search = Search {
            source: self,
            slot: index,
            target,
            boundary,
            base,
            end,
            prefix,
        };
        let mut trials = Vec::new();
        for input in first..boundary {
            let press = search.probe(Plan {
                input,
                policy: Policy::Press,
            })?;
            trials.push(press);
            if let Some(Block::Swing {
                attack,
                start_input,
                ..
            }) = press.attempt.and_then(|v| v.blocked)
            {
                if start_input < base || start_input >= input {
                    return Err("evasion_diverged");
                }
                if attack == Attack::Heavy {
                    let light = search.probe(Plan {
                        input,
                        policy: Policy::Lighten { start_input },
                    })?;
                    trials.push(light);
                    if let Some(Block::Swing {
                        start_input: again, ..
                    }) = light.attempt.and_then(|a| a.blocked)
                    {
                        let release_input = start_input + search.prefix.weapon(false).duration();
                        if again >= release_input {
                            trials.push(search.probe(Plan {
                                input,
                                policy: Policy::LightOnce {
                                    start_input,
                                    release_input,
                                },
                            })?);
                        }
                    }
                }
                trials.push(search.probe(Plan {
                    input,
                    policy: Policy::HoldFire { start_input },
                })?);
            }
        }
        let selected = trials
            .iter()
            .enumerate()
            .filter(|(_, v)| v.outcome == Outcome::Evaded)
            .min_by_key(|(_, v)| v.key())
            .map(|(i, _)| i);
        let (save, changes) = match selected {
            Some(i) => {
                let (save, edits) = search.materialize(trials[i])?;
                (Some(save), edits)
            }
            None => (None, Vec::new()),
        };
        Ok(Evasion {
            version: 1,
            boundary,
            slot,
            original: target,
            original_end: self.tick,
            original_trace: self.trace.clone(),
            recorded_until_exclusive: end,
            trials,
            selected,
            changes,
            save,
        })
    }
}
