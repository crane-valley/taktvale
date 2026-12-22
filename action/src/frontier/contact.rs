//! Reconstruct the decisions on the input immediately before a saved boundary.
pub mod evasion;
use super::*;
use hunt::{ADVERSARY, Check, Decision, Hit, PLAYERS, Zone};
use std::time::Instant;

/// Maximum recorded combat inputs on each side of a contact.
pub const CONTEXT_INPUTS: u32 = 8;

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Attack {
    Light,
    Heavy,
    Sweep,
    Crash,
    Ripple,
}

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
pub struct Window {
    pub attack: Attack,
    pub start_input: u32,
    pub open_input: u32,
    pub close_exclusive: u32,
}

impl Window {
    fn at(encounter: &hunt::Hunt, before: &hunt::State, offset: u32, hit: Hit) -> Result<Self> {
        // Windup is positive. A simultaneous knockout can clear the swing after the check.
        let start_input = offset + hit.start;
        let (attack, open_input, close_exclusive) = if hit.attacker == ADVERSARY {
            let cast = before.boss.cast.ok_or("missing_cast")?;
            let pattern = encounter.pattern(cast.index);
            let attack = match pattern.kind {
                hunt::Pattern::Sweep => Attack::Sweep,
                hunt::Pattern::Crash => Attack::Crash,
                hunt::Pattern::Ripple => Attack::Ripple,
            };
            let open = start_input + u32::from(pattern.windup);
            (attack, open, open + u32::from(pattern.active))
        } else {
            let swing = before.members[hit.attacker as usize]
                .swing
                .ok_or("missing_swing")?;
            let weapon = encounter.weapon(swing.heavy);
            let attack = if swing.heavy {
                Attack::Heavy
            } else {
                Attack::Light
            };
            let start = start_input + u32::from(weapon.windup);
            let id = i64::from(hit.window);
            let from = weapon.path.partition_point(|s| s[0] < id);
            let end = weapon.path.partition_point(|s| s[0] <= id);
            (attack, start + from as u32, start + end as u32)
        };
        Ok(Self {
            attack,
            start_input,
            open_input,
            close_exclusive,
        })
    }
}

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
pub struct Impact {
    pub boundary: u32,
    pub zone: Zone,
}

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
pub struct Contact {
    pub check: Check,
    pub window: Window,
    pub earlier_hit: Option<Impact>,
    pub hp_removed: u32,
}

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Block {
    Down {
        recover_input: u32,
    },
    Swing {
        attack: Attack,
        start_input: u32,
        release_input: u32,
    },
    Dodging {
        until_exclusive: u32,
    },
    Stamina {
        available: u16,
        required: u16,
    },
    Cooldown {
        ready_input: u32,
    },
}

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub input: u32,
    pub accepted: bool,
    pub blocked: Option<Block>,
}

#[derive(Clone, Copy, Serialize, Debug, Eq, PartialEq)]
pub struct Defence {
    pub last_attempt: Option<Attempt>,
    pub last_accepted_input: Option<u32>,
    pub protected_until_exclusive: Option<u32>,
    pub protected: bool,
}

#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Nearby {
    pub input: u32,
    pub incoming: [Option<Decision>; PLAYERS],
    pub strikes: Vec<Hit>,
    pub dodges: Vec<u8>,
}

#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Timing {
    pub input: u32,
    pub checks: usize,
    pub inspect_ns: u64,
}

#[derive(Serialize, Debug, Eq, PartialEq)]
pub struct Explanation {
    pub version: u8,
    pub boundary: u32,
    pub input: u32,
    pub fight_tick: u32,
    pub commands: Commands,
    pub contacts: Vec<Contact>,
    pub defence: [Defence; PLAYERS],
    pub nearby: Vec<Nearby>,
    pub state: String,
    pub trace: String,
    pub verified_end: u32,
    pub end_state: String,
    pub end_trace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<Vec<Timing>>,
}

#[derive(Default)]
struct History {
    attempts: [Option<Attempt>; PLAYERS],
    blade: [[Option<(u32, Impact)>; 8]; PLAYERS],
    hazard: [Option<(u32, Impact)>; PLAYERS],
}

impl History {
    fn slot(&mut self, h: Hit) -> &mut Option<(u32, Impact)> {
        if h.attacker == ADVERSARY {
            &mut self.hazard[h.target as usize]
        } else {
            &mut self.blade[h.attacker as usize][usize::from(h.window) - 1]
        }
    }

    fn observe(
        &mut self,
        input: u32,
        commands: Commands,
        hunt: &hunt::Hunt,
        before: &hunt::State,
        events: &hunt::Events,
    ) -> Result<()> {
        if before.boss.hp == 0 {
            return Ok(());
        }
        let t = before.tick;
        let offset = input - t;
        for (i, cmd) in commands.iter().enumerate() {
            if cmd.button != Button::Dodge {
                continue;
            }
            let m = before.members[i];
            let accepted = events.dodges.contains(&(i as u8));
            // Record the first closed gate at input time, before stamina recovery or damage.
            let blocked = if accepted {
                None
            } else if m.hp == 0 && t < m.recover_at {
                Some(Block::Down {
                    recover_input: offset + m.recover_at,
                })
            } else if let Some(s) = m.swing
                && t < s.start + hunt.weapon(s.heavy).duration()
            {
                Some(Block::Swing {
                    attack: if s.heavy {
                        Attack::Heavy
                    } else {
                        Attack::Light
                    },
                    start_input: offset + s.start,
                    release_input: offset + s.start + hunt.weapon(s.heavy).duration(),
                })
            } else if t < m.dodge_until {
                Some(Block::Dodging {
                    until_exclusive: offset + m.dodge_until,
                })
            } else if m.stamina < hunt::DODGE_COST {
                Some(Block::Stamina {
                    available: m.stamina,
                    required: hunt::DODGE_COST,
                })
            } else if t < m.dodge_ready {
                Some(Block::Cooldown {
                    ready_input: offset + m.dodge_ready,
                })
            } else {
                return Err("unexplained_dodge");
            };
            self.attempts[i] = Some(Attempt {
                input,
                accepted,
                blocked,
            });
        }
        Ok(())
    }

    fn defence(&self, hunt: &hunt::Hunt, offset: u32) -> [Defence; PLAYERS] {
        let after = hunt.state();
        std::array::from_fn(|i| {
            let until = after.members[i].dodge_until;
            Defence {
                last_attempt: self.attempts[i],
                last_accepted_input: until.checked_sub(hunt::DODGE_TICKS).map(|s| s + offset),
                protected_until_exclusive: (until > 0).then_some(until + offset),
                protected: after.tick <= until,
            }
        })
    }

    fn resolve(
        &mut self,
        input: u32,
        before: &hunt::State,
        hunt: &hunt::Hunt,
        events: &hunt::Events,
        checks: &[Check],
    ) -> Result<Vec<Contact>> {
        let mut strikes = events.strikes.iter();
        let mut hp = before.boss.hp;
        let mut out = Vec::with_capacity(checks.len());
        for &check in checks {
            let hit = check.candidate;
            let earlier_hit = self
                .slot(hit)
                .filter(|(start, _)| *start == hit.start)
                .map(|(_, impact)| impact);
            let window = Window::at(hunt, before, input - before.tick, hit)?;
            if !(window.open_input..window.close_exclusive).contains(&input)
                || (check.result == Decision::AlreadyHit && earlier_hit.is_none())
            {
                return Err("contact_window_diverged");
            }
            let hp_removed = if check.result != Decision::Hit {
                0
            } else {
                if strikes.next() != Some(&hit) {
                    return Err("strike_diverged");
                }
                if hit.target == ADVERSARY {
                    let removed = hp.min(u32::from(hit.damage));
                    hp -= removed;
                    removed
                } else {
                    // A member who stood up started at full health and can take only one hazard.
                    let i = hit.target as usize;
                    if events.stood.contains(&hit.target) {
                        u32::from(hit.damage)
                    } else {
                        u32::from(
                            before.members[i]
                                .hp
                                .checked_sub(hunt.state().members[i].hp)
                                .ok_or("strike_diverged")?,
                        )
                    }
                }
            };
            out.push(Contact {
                check,
                window,
                earlier_hit,
                hp_removed,
            });
        }
        if strikes.next().is_some() || hp != hunt.state().boss.hp {
            return Err("strike_diverged");
        }
        Ok(out)
    }
}

impl Save {
    /// Explain the transition ending at `boundary` on the recorded expedition clock.
    pub fn explain(&self, boundary: u32, timed: bool) -> Result<Explanation> {
        if boundary == 0 || boundary > self.tick {
            return Err("invalid_boundary");
        }
        self.verify()?;
        let focus = boundary - 1;
        let near = focus.saturating_sub(CONTEXT_INPUTS)..=focus + CONTEXT_INPUTS;
        let mut nearby = Vec::new();
        let mut timing = timed.then(Vec::new);
        let mut history = History::default();
        let mut log = Journal::new(self.mission.clone())?;
        let mut report = None;
        for input in 0..self.tick {
            let commands = self.at(input)?;
            if log.game().state().stage != Stage::Encounter {
                if input == focus {
                    return Err("not_a_combat_input");
                }
                log.step(commands)?;
                continue;
            }
            let before = *log.game().hunt().state();
            let (activity, checks) = if near.contains(&input) {
                let start = timed.then(Instant::now);
                let (events, checks) = log.inspect(commands)?;
                if let (Some(start), Some(rows)) = (start, &mut timing) {
                    rows.push(Timing {
                        input,
                        checks: checks.len(),
                        inspect_ns: start.elapsed().as_nanos() as u64,
                    });
                }
                (events, checks)
            } else {
                (log.step(commands)?, Vec::new())
            };
            let combat = activity.combat.ok_or("missing_combat")?;
            let hunt = log.game().hunt();
            if input <= focus {
                history.observe(input, commands, hunt, &before, &combat)?;
            }
            if input == focus {
                report = Some(Explanation {
                    version: 1,
                    boundary,
                    input,
                    fight_tick: before.tick,
                    commands,
                    contacts: history.resolve(input, &before, hunt, &combat, &checks)?,
                    defence: history.defence(hunt, input - before.tick),
                    nearby: vec![],
                    state: log.game().digest(),
                    trace: log.game().trace(),
                    verified_end: self.tick,
                    end_state: self.state.clone(),
                    end_trace: self.trace.clone(),
                    timing: None,
                });
            }
            if input < focus {
                for &hit in &combat.strikes {
                    *history.slot(hit) = Some((
                        hit.start,
                        Impact {
                            boundary: input + 1,
                            zone: hit.zone,
                        },
                    ));
                }
            }
            if near.contains(&input) {
                let mut incoming = [None; PLAYERS];
                for c in &checks {
                    if c.candidate.attacker == ADVERSARY {
                        incoming[c.candidate.target as usize] = Some(c.result);
                    }
                }
                nearby.push(Nearby {
                    input,
                    incoming,
                    strikes: combat.strikes,
                    dodges: combat.dodges,
                });
            }
        }
        if log.game().trace() != self.trace || log.game().digest() != self.state {
            return Err("inspection_diverged");
        }
        let mut report = report.ok_or("not_a_combat_input")?;
        report.nearby = nearby;
        report.timing = timing;
        Ok(report)
    }
}

#[cfg(test)]
mod tests;
