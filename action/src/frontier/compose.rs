//! Compile phase-relative authoring cues into ordinary expedition controls.

use super::{
    Button, Effect, Events, Game, Input, Journal, MAX_SPANS, MAX_TICKS, Mission, Progress, Save,
    Span, Stage,
};
use crate::hunt;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

pub const MAX_BYTES: usize = super::MAX_BYTES;
pub const MAX_CUES: usize = MAX_SPANS;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CueStage {
    Encounter,
    Return,
}

impl CueStage {
    fn stage(self) -> Stage {
        match self {
            Self::Encounter => Stage::Encounter,
            Self::Return => Stage::Return,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    pub stage: CueStage,
    pub offset: u32,
    pub slot: u8,
    pub ticks: u32,
    pub input: Input,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub version: u8,
    pub cues: Vec<Cue>,
}

pub const MAX_BRIEF: usize = super::MAX_BYTES + MAX_BYTES + 4096;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    pub mission: Mission,
    pub sheet: Sheet,
}

pub fn example() -> Result<Brief, &'static str> {
    let mut mission = Mission::read(super::SAMPLE.as_bytes())?;
    // A traveler held in front of the face lands more crown strikes.
    // Keep Cold Signal alive through the crash and its recovery shot.
    mission.boss.health = 525;
    let sheet = Sheet::read(include_bytes!("../../examples/emberford-cues.json"))?;
    Ok(Brief { mission, sheet })
}

impl Sheet {
    pub fn read(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_BYTES {
            return Err("input_limit");
        }
        let sheet: Self = serde_json::from_slice(bytes).map_err(|_| "invalid_cue_sheet")?;
        let raw: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| "invalid_cue_sheet")?;
        if serde_json::to_value(&sheet).map_err(|_| "invalid_cue_sheet")? != raw {
            return Err("invalid_cue_sheet");
        }
        sheet.check(MAX_TICKS).map_err(|e| e.code)?;
        Ok(sheet)
    }

    fn check(&self, end: u32) -> Result<(), Problem> {
        if self.version != 1 {
            return Err(Problem::new("cue_sheet_version"));
        }
        if self.cues.len() > MAX_CUES {
            return Err(Problem::new("cue_limit"));
        }
        for (i, cue) in self.cues.iter().enumerate() {
            if cue.slot >= 4 || cue.ticks == 0 || !cue.input.valid() {
                return Err(Problem::new("invalid_cue").for_cue(i, cue));
            }
            if matches!(
                (cue.stage, cue.input.button),
                (CueStage::Encounter, Button::Use | Button::Eat)
                    | (
                        CueStage::Return,
                        Button::Light | Button::Heavy | Button::Dodge | Button::Jump
                    )
            ) {
                return Err(Problem::new("cue_button").for_cue(i, cue));
            }
            if cue.offset.checked_add(cue.ticks).is_none_or(|n| n > end) {
                return Err(Problem::new("cue_budget").for_cue(i, cue));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Impact {
    pub tick: u32,
    pub swing_tick: u32,
    pub damage: u16,
    pub zone: hunt::Zone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ResolvedCue {
    pub cue: usize,
    pub stage: CueStage,
    pub slot: u8,
    pub anchor: u32,
    pub tick: u32,
    pub ticks: u32,
    pub button: Button,
    pub first_start: Option<u32>,
    pub first_hit: Option<Impact>,
    pub first_receipt: Option<Effect>,
}

#[derive(Debug, Serialize)]
pub struct Composition {
    pub save: Save,
    pub progress: Progress,
    pub stage: Stage,
    pub resolved: Vec<ResolvedCue>,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflicting_cue: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue_stage: Option<CueStage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Box<Progress>>,
}

impl Problem {
    fn new(code: &'static str) -> Self {
        Self {
            code,
            cue: None,
            conflicting_cue: None,
            slot: None,
            tick: None,
            cue_stage: None,
            stage: None,
            boundary: None,
            progress: None,
        }
    }
    fn for_cue(mut self, index: usize, cue: &Cue) -> Self {
        self.cue = Some(index);
        self.slot = Some(cue.slot);
        self.cue_stage = Some(cue.stage);
        self
    }
    fn at(mut self, tick: u32) -> Self {
        self.tick = Some(tick);
        self
    }
    fn in_game(mut self, game: &Game) -> Self {
        let state = game.state();
        self.stage = Some(state.stage);
        self.boundary = Some(state.tick);
        self.progress = Some(Box::new(state.progress.clone()));
        self
    }
}

#[derive(Clone, Copy)]
enum Slot {
    Fixed,
    Relative(usize),
}

fn enter_stage(
    game: &Game,
    sheet: &Sheet,
    slots: &mut [[Option<Slot>; 4]],
    resolved: &mut [Option<ResolvedCue>],
) -> Result<(), Problem> {
    let state = game.state();
    for (i, cue) in sheet.cues.iter().enumerate() {
        if cue.stage.stage() != state.stage {
            continue;
        }
        let tick = state.tick + cue.offset;
        let end = tick + cue.ticks;
        let problem = |code| Problem::new(code).for_cue(i, cue).in_game(game);
        let rows = slots
            .get_mut(tick as usize..end as usize)
            .ok_or_else(|| problem("cue_budget").at(tick))?;
        for (offset, row) in rows.iter_mut().enumerate() {
            let slot = &mut row[usize::from(cue.slot)];
            let at = tick + offset as u32;
            match *slot {
                Some(Slot::Fixed) => return Err(problem("cue_overlaps_control").at(at)),
                Some(Slot::Relative(other)) => {
                    let mut duplicate = problem("cue_overlap").at(at);
                    duplicate.conflicting_cue = Some(other);
                    return Err(duplicate);
                }
                None => *slot = Some(Slot::Relative(i)),
            }
        }
        resolved[i] = Some(ResolvedCue {
            cue: i,
            stage: cue.stage,
            slot: cue.slot,
            anchor: state.tick,
            tick,
            ticks: cue.ticks,
            button: cue.input.button,
            first_start: None,
            first_hit: None,
            first_receipt: None,
        });
    }
    Ok(())
}

fn observe(
    game: &Game,
    events: &Events,
    slots: &[[Option<Slot>; 4]],
    resolved: &mut [ResolvedCue],
) {
    let tick = game.state().tick - 1;
    for (i, slot) in slots[tick as usize].iter().enumerate() {
        let Some(Slot::Relative(index)) = slot else {
            continue;
        };
        let cue = &mut resolved[*index];
        if matches!(cue.button, Button::Use | Button::Eat)
            && let Some(r) = events.actions.iter().find(|r| r.slot == cue.slot)
        {
            cue.first_receipt.get_or_insert(r.effect);
        }
        if events
            .combat
            .as_ref()
            .is_some_and(|c| c.starts[i].is_some())
        {
            cue.first_start.get_or_insert(tick);
        }
    }
    // A strike can land well after the cue ends. Attribute it by the
    // attack's start on the encounter clock, never by the current button.
    if let (Some(combat), Some(entered)) = (&events.combat, game.state().progress.entered) {
        for hit in combat
            .strikes
            .iter()
            .filter(|h| h.target == hunt::ADVERSARY)
        {
            let swing_tick = entered + 1 + hit.start;
            if let Some(Slot::Relative(index)) =
                slots[swing_tick as usize][usize::from(hit.attacker)]
            {
                let cue = &mut resolved[index];
                cue.first_hit.get_or_insert(Impact {
                    tick,
                    swing_tick,
                    damage: hit.damage,
                    zone: hit.zone,
                });
            }
        }
    }
}

pub fn compose(mission: Mission, sheet: &Sheet) -> Result<Composition, Problem> {
    compose_with(mission, sheet, (), |_, _, _| {}).map(|(guide, ())| guide)
}

/// Build a private index during the compiled guide's replay. Publish it only
/// after every command, lane, final state and trace agrees with the cue trial.
pub fn compose_with<T>(
    mission: Mission,
    sheet: &Sheet,
    mut index: T,
    mut visit: impl FnMut(&mut T, &Game, &Events),
) -> Result<(Composition, T), Problem> {
    sheet.check(mission.ticks.min(MAX_TICKS))?;
    if sheet.cues.len() > MAX_SPANS.saturating_sub(mission.controls.len()) {
        return Err(Problem::new("cue_limit"));
    }
    let mut trial = Journal::new(mission).map_err(Problem::new)?;
    let mut slots = vec![[None; 4]; trial.game().mission().ticks as usize];
    for span in &trial.game().mission().controls {
        for row in &mut slots[span.tick as usize..(span.tick + span.ticks) as usize] {
            row[usize::from(span.slot)] = Some(Slot::Fixed);
        }
    }

    let mut resolved: Vec<Option<ResolvedCue>> = vec![None; sheet.cues.len()];
    while !trial.game().finished() {
        let state = trial.game().state();
        let (tick, stage) = (state.tick, state.stage);
        let mut inputs = trial.game().scripted();
        for (input, slot) in inputs.iter_mut().zip(slots[tick as usize]) {
            if let Some(Slot::Relative(i)) = slot {
                *input = sheet.cues[i].input;
            }
        }
        trial
            .step(inputs)
            .map_err(|code| Problem::new(code).at(tick).in_game(trial.game()))?;
        let state = trial.game().state();
        if state.stage != stage || trial.game().finished() {
            if let Some(cue) = resolved
                .iter()
                .flatten()
                .find(|cue| cue.stage.stage() == stage && cue.tick + cue.ticks > state.tick)
            {
                return Err(Problem::new("cue_crosses_stage")
                    .for_cue(cue.cue, &sheet.cues[cue.cue])
                    .at(cue.tick.max(state.tick))
                    .in_game(trial.game()));
            }
            if !trial.game().finished() {
                enter_stage(trial.game(), sheet, &mut slots, &mut resolved)?;
            }
        }
    }

    if let Some(i) = resolved.iter().position(Option::is_none) {
        return Err(Problem::new("cue_unreached")
            .for_cue(i, &sheet.cues[i])
            .in_game(trial.game()));
    }
    let mut resolved: Vec<_> = resolved.into_iter().flatten().collect();
    let mut compiled = trial.game().mission().clone();
    compiled.controls.extend(resolved.iter().map(|cue| Span {
        tick: cue.tick,
        ticks: cue.ticks,
        slot: cue.slot,
        input: sheet.cues[cue.cue].input,
    }));

    // Re-run the normal guide; the compiled mission has a new identity.
    let trial = trial.save();
    let mut replay = Journal::new(compiled).map_err(Problem::new)?;
    while !replay.game().finished() {
        let game = replay.game();
        let inputs = trial
            .at(game.state().tick)
            .map_err(|_| Problem::new("composition_diverged").in_game(game))?;
        if inputs != game.scripted() {
            return Err(Problem::new("composition_diverged").in_game(game));
        }
        let events = replay
            .step(inputs)
            .map_err(|code| Problem::new(code).in_game(replay.game()))?;
        observe(replay.game(), &events, &slots, &mut resolved);
        visit(&mut index, replay.game(), &events);
    }
    let save = replay.save();
    if (save.tick, &save.lanes, &save.trace, &save.state)
        != (trial.tick, &trial.lanes, &trial.trace, &trial.state)
    {
        return Err(Problem::new("composition_diverged").in_game(replay.game()));
    }
    let state = replay.game().state();
    Ok((
        Composition {
            save,
            progress: state.progress.clone(),
            stage: state.stage,
            resolved,
        },
        index,
    ))
}
