//! The camera clock is an expedition boundary. Input t produces boundary t+1.
use super::{Source, bytes};
use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{
    frontier::{self, Journal, Save, Stage, compose},
    hunt::{self, Check},
};
use taktvale_bellback::battle::models::Encounter;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Entry,
    Swing,
    Dodge,
    Jump,
    Contact,
    Hurt,
    Defeat,
    Last,
}

#[derive(Default, Debug, Serialize)]
pub struct Marks {
    pub entry: Option<u32>,
    pub swing: Option<u32>,
    pub dodge: Option<u32>,
    pub jump: Option<u32>,
    pub contact: Option<u32>,
    pub hurt: Option<u32>,
    pub defeat: Option<u32>,
    pub last: Option<u32>,
}

impl Marks {
    pub fn at(&self, event: Event) -> Option<u32> {
        match event {
            Event::Entry => self.entry,
            Event::Swing => self.swing,
            Event::Dodge => self.dodge,
            Event::Jump => self.jump,
            Event::Contact => self.contact,
            Event::Hurt => self.hurt,
            Event::Defeat => self.defeat,
            Event::Last => self.last,
        }
    }

    fn observe(&mut self, t: u32, fight: Option<hunt::Events>) {
        self.entry.get_or_insert(t);
        self.last = Some(t);
        let Some(e) = fight else { return };
        for start in e.starts.into_iter().flatten() {
            let event = match start {
                hunt::Button::Light | hunt::Button::Heavy => &mut self.swing,
                hunt::Button::Dodge => &mut self.dodge,
                hunt::Button::Jump => &mut self.jump,
                hunt::Button::Wait => continue,
            };
            event.get_or_insert(t);
        }
        for hit in e.strikes {
            if hit.target == hunt::ADVERSARY {
                self.contact.get_or_insert(t);
            } else {
                self.hurt.get_or_insert(t);
            }
        }
        if e.defeat {
            self.defeat.get_or_insert(t);
        }
    }

    pub fn contains(&self, t: u32) -> bool {
        matches!((self.entry,self.last),(Some(first),Some(last)) if (first..=last).contains(&t))
    }
}

pub struct Take {
    pub tape: Save,
    pub marks: Marks,
    pub stage: Stage,
}

fn guide(source: &Source) -> Result<Save> {
    let brief = match source {
        Source::Recording(file) => {
            let tape = Save::read(&bytes(file, frontier::MAX_SAVE)?).map_err(|e| anyhow!(e))?;
            tape.verify().map_err(|e| anyhow!(e))?;
            return Ok(tape);
        }
        Source::Brief(file) => {
            let data = bytes(file, compose::MAX_BRIEF)?;
            let b: compose::Brief = serde_json::from_slice(&data)?;
            ensure!(
                serde_json::from_slice::<Value>(&data)? == serde_json::to_value(&b)?,
                "Expected a named expedition brief"
            );
            ensure!(
                serde_json::to_vec(&b.sheet)?.len() <= compose::MAX_BYTES,
                "Cue sheet exceeds its byte limit"
            );
            b
        }
        Source::Sample => compose::example().map_err(|e| anyhow!(e))?,
    };
    let trial = compose::compose(brief.mission, &brief.sheet)
        .map_err(|error| anyhow!("Could not compile guide: {}", json!(error)))?;
    Ok(trial.save)
}

impl Take {
    pub fn load(source: &Source) -> Result<Self> {
        Self::index(guide(source)?)
    }

    pub(super) fn index(tape: Save) -> Result<Self> {
        let mut trip = Journal::new(tape.mission.clone()).map_err(|e| anyhow!(e))?;
        let mut marks = Marks::default();
        for input in 0..tape.tick {
            let events = trip
                .step(tape.at(input).map_err(|e| anyhow!(e))?)
                .map_err(|e| anyhow!(e))?;
            if trip.game().state().stage == Stage::Encounter {
                marks.observe(input + 1, events.combat);
            }
        }
        ensure!(trip.save() == tape, "Expedition replay diverged");
        Ok(Self {
            tape,
            marks,
            stage: trip.game().state().stage,
        })
    }

    pub fn identity(&self) -> Value {
        json!({"boundaries":self.marks,"expedition_end":self.tape.tick,"stage":self.stage,
            "mission":self.tape.source,"state":self.tape.state,"trace":self.tape.trace})
    }
}

pub struct Playback {
    pub trip: Journal,
    pub models: Encounter,
    pub checks: Vec<Check>,
    pub events: Option<hunt::Events>,
}

impl Playback {
    pub fn new(take: &Take) -> Result<Self> {
        Ok(Self {
            trip: Journal::new(take.tape.mission.clone()).map_err(|e| anyhow!(e))?,
            models: Encounter::default(),
            checks: Vec::new(),
            events: None,
        })
    }

    pub fn boundary(&self) -> u32 {
        self.trip.game().state().tick
    }

    pub fn advance(&mut self, commands: frontier::Commands) -> Result<()> {
        let before = *self.trip.game().hunt().state();
        let (events, checks) = self.trip.inspect(commands).map_err(|e| anyhow!(e))?;
        if events.combat.is_some() {
            self.models
                .advance(&before, self.trip.game().hunt(), &checks);
        }
        self.events = events.combat;
        self.checks = checks;
        Ok(())
    }

    pub fn seek(&mut self, take: &Take, t: u32) -> Result<()> {
        ensure!(
            take.marks.contains(t),
            "Boundary {t} is outside the recorded fight. Run plan to list boundaries"
        );
        if t < self.boundary() {
            *self = Self::new(take)?;
        }
        while self.boundary() < t {
            self.advance(take.tape.at(self.boundary()).map_err(|e| anyhow!(e))?)?;
        }
        ensure!(
            self.trip.game().state().stage == Stage::Encounter,
            "Expected a fight at boundary {t}"
        );
        Ok(())
    }
}
