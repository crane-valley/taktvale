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
    Departure,
    Gather,
    Forge,
    Fire,
    Rally,
    Return,
    Delivery,
    Freeze,
    End,
    Entry,
    Swing,
    Dodge,
    Jump,
    Contact,
    Sweep,
    Crash,
    Ripple,
    Hurt,
    Defeat,
    Last,
}

impl Event {
    pub fn action(self) -> bool {
        matches!(
            self,
            Self::Gather | Self::Forge | Self::Fire | Self::Rally | Self::Delivery
        )
    }
    pub fn fighter(self) -> bool {
        matches!(
            self,
            Self::Swing | Self::Jump | Self::Dodge | Self::Contact | Self::Hurt
        )
    }

    pub fn trail(self) -> bool {
        self.action()
            || matches!(
                self,
                Self::Departure | Self::Return | Self::Freeze | Self::End
            )
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Moment {
    pub boundary: u32,
    pub slot: u8,
    pub site: usize,
}

#[derive(Default, Debug, Serialize)]
pub struct Route {
    gather: Option<Moment>,
    forge: Option<Moment>,
    fire: Option<Moment>,
    rally: Option<Moment>,
    returned: Option<u32>,
    delivery: Option<Moment>,
    freeze: Option<u32>,
    end: u32,
}

impl Route {
    fn observe(&mut self, boundary: u32, actions: &[frontier::Receipt]) {
        use frontier::Effect;
        for action in actions {
            let Some(site) = action.site else { continue };
            let first = match action.effect {
                Effect::Gathered => &mut self.gather,
                Effect::Forged => &mut self.forge,
                Effect::Built => &mut self.fire,
                Effect::Reached => &mut self.rally,
                Effect::Delivered => &mut self.delivery,
                _ => continue,
            };
            first.get_or_insert(Moment {
                boundary,
                slot: action.slot,
                site,
            });
        }
    }

    pub fn subject(&self, event: Event) -> Option<Moment> {
        match event {
            Event::Gather => self.gather,
            Event::Forge => self.forge,
            Event::Fire => self.fire,
            Event::Rally => self.rally,
            Event::Delivery => self.delivery,
            _ => None,
        }
    }
}

#[derive(Default, Debug, Serialize)]
pub struct Marks {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
    pub entry: Option<u32>,
    pub swing: Option<u32>,
    pub dodge: Option<u32>,
    pub jump: Option<u32>,
    pub contact: Option<u32>,
    pub hurt: Option<u32>,
    pub defeat: Option<u32>,
    pub last: Option<u32>,
    #[serde(skip)]
    pub attacks: [Option<u32>; 3],
    #[serde(skip)]
    pub subjects: Vec<(Event, u8)>,
}

impl Marks {
    pub fn at(&self, event: Event) -> Option<u32> {
        match event {
            Event::Departure => self.route.as_ref().map(|_| 0),
            Event::Gather => self.route.as_ref()?.gather.map(|v| v.boundary),
            Event::Forge => self.route.as_ref()?.forge.map(|v| v.boundary),
            Event::Fire => self.route.as_ref()?.fire.map(|v| v.boundary),
            Event::Rally => self.route.as_ref()?.rally.map(|v| v.boundary),
            Event::Return => self.route.as_ref()?.returned,
            Event::Delivery => self.route.as_ref()?.delivery.map(|v| v.boundary),
            Event::Freeze => self.route.as_ref()?.freeze,
            Event::End => Some(self.route.as_ref()?.end),
            Event::Entry => self.entry,
            Event::Swing => self.swing,
            Event::Dodge => self.dodge,
            Event::Jump => self.jump,
            Event::Contact => self.contact,
            Event::Sweep => self.attacks[0],
            Event::Crash => self.attacks[1],
            Event::Ripple => self.attacks[2],
            Event::Hurt => self.hurt,
            Event::Defeat => self.defeat,
            Event::Last => self.last,
        }
    }

    fn observe(&mut self, t: u32, h: &hunt::Hunt, fight: Option<hunt::Events>) {
        self.entry.get_or_insert(t);
        self.last = Some(t);
        let Some(e) = fight else { return };
        let state = h.state();
        if let Some(cast) = state.boss.cast
            && (state.boss.hp > 0 || e.defeat)
        {
            let action = h.pattern(cast.index);
            if state.tick == cast.start + u32::from(action.windup) + 1 {
                let lane = match action.kind {
                    hunt::Pattern::Sweep => 0,
                    hunt::Pattern::Crash => 1,
                    hunt::Pattern::Ripple => 2,
                };
                self.attacks[lane].get_or_insert(t);
            }
        }
        for (slot, start) in e.starts.into_iter().enumerate() {
            let Some(start) = start else { continue };
            let (event, mark) = match start {
                hunt::Button::Light | hunt::Button::Heavy => (Event::Swing, &mut self.swing),
                hunt::Button::Dodge => (Event::Dodge, &mut self.dodge),
                hunt::Button::Jump => (Event::Jump, &mut self.jump),
                hunt::Button::Wait => continue,
            };
            if mark.is_none() {
                *mark = Some(t);
                self.subjects.push((event, slot as u8));
            }
        }
        for hit in e.strikes {
            let (event, mark, slot) = if hit.target == hunt::ADVERSARY {
                (Event::Contact, &mut self.contact, hit.attacker)
            } else {
                (Event::Hurt, &mut self.hurt, hit.target)
            };
            if mark.is_none() {
                *mark = Some(t);
                self.subjects.push((event, slot));
            }
        }
        if e.defeat {
            self.defeat.get_or_insert(t);
        }
    }

    pub fn visible(&self, t: u32) -> bool {
        self.route
            .as_ref()
            .map_or_else(|| self.contains(t), |r| t <= r.end)
    }
    pub fn contains(&self, t: u32) -> bool {
        matches!((self.entry,self.last),(Some(first),Some(last)) if (first..=last).contains(&t))
    }
}

pub struct Take {
    pub tape: Save,
    pub marks: Marks,
    pub stage: Stage,
    resume: bool,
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

    pub fn expedition(source: &Source) -> Result<Self> {
        let tape = guide(source)?;
        taktvale_bellback::journey::extents(&tape.mission)?;
        let mut take = Self::scan(tape, true)?;
        take.resume &= matches!(source, Source::Recording(_));
        Ok(take)
    }

    pub(super) fn index(tape: Save) -> Result<Self> {
        Self::scan(tape, false)
    }
    pub(super) fn scan(tape: Save, route: bool) -> Result<Self> {
        let mut trip = Journal::new(tape.mission.clone()).map_err(|e| anyhow!(e))?;
        let mut marks = Marks {
            route: route.then_some(Route {
                end: tape.tick,
                ..Route::default()
            }),
            ..Marks::default()
        };
        for input in 0..tape.tick {
            let events = trip
                .step(tape.at(input).map_err(|e| anyhow!(e))?)
                .map_err(|e| anyhow!(e))?;
            if let Some(r) = &mut marks.route {
                r.observe(input + 1, &events.actions);
                if events.returned {
                    r.returned = Some(input + 1);
                }
                if events.frozen.is_some() {
                    r.freeze = Some(input + 1);
                }
            }
            if trip.game().state().stage == Stage::Encounter {
                marks.observe(input + 1, trip.game().hunt(), events.combat);
            }
        }
        ensure!(trip.save() == tape, "Expedition replay diverged");
        Ok(Self {
            tape,
            marks,
            stage: trip.game().state().stage,
            resume: !trip.game().finished(),
        })
    }

    pub fn opening(&self, resume: bool) -> Option<u32> {
        if self.marks.route.is_some() {
            return Some(if resume && self.resume {
                self.tape.tick
            } else {
                0
            });
        }
        if resume && self.stage == Stage::Encounter {
            Some(self.tape.tick)
        } else {
            self.marks.entry
        }
    }

    pub fn identity(&self) -> Value {
        json!({"boundaries":self.marks,"expedition_end":self.tape.tick,"stage":self.stage,
            "mission":self.tape.source,"state":self.tape.state,"trace":self.tape.trace})
    }
}

pub struct Playback {
    pub trip: Journal,
    pub models: Encounter,
    pub pickups: taktvale_bellback::journey::pickup::Pickups,
    pub checks: Vec<Check>,
    pub events: Option<hunt::Events>,
    pub activity: frontier::Events,
}

impl Playback {
    pub fn new(take: &Take) -> Result<Self> {
        Ok(Self {
            trip: Journal::new(take.tape.mission.clone()).map_err(|e| anyhow!(e))?,
            models: Encounter::default(),
            pickups: Default::default(),
            checks: Vec::new(),
            events: None,
            activity: frontier::Events::default(),
        })
    }

    pub fn boundary(&self) -> u32 {
        self.trip.game().state().tick
    }

    pub fn advance(&mut self, commands: frontier::Commands) -> Result<()> {
        let before = *self.trip.game().hunt().state();
        let (mut events, checks) = self.trip.inspect(commands).map_err(|e| anyhow!(e))?;
        if events.combat.is_some() {
            self.models
                .advance(&before, self.trip.game().hunt(), &checks);
        }
        self.pickups.advance(self.trip.game(), &events);
        self.events = events.combat.take();
        self.activity = events;
        self.checks = checks;
        Ok(())
    }

    pub fn seek(&mut self, take: &Take, t: u32) -> Result<()> {
        ensure!(
            take.marks.visible(t),
            "Boundary {t} is outside the recorded view. Run plan to list boundaries"
        );
        if t < self.boundary() {
            *self = Self::new(take)?;
        }
        while self.boundary() < t {
            self.advance(take.tape.at(self.boundary()).map_err(|e| anyhow!(e))?)?;
        }
        ensure!(
            take.marks.route.is_some() || self.trip.game().state().stage == Stage::Encounter,
            "Expected a fight at boundary {t}"
        );
        Ok(())
    }
}
