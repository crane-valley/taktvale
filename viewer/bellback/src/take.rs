//! The camera clock is an expedition boundary. Input t produces boundary t+1.
use super::{Source, bytes};
use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::{
    frontier::{
        self, Journal, Save, Stage, compose,
        crew::{Placement, Recording},
        world::MAX_WORLD_SAVE,
    },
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
    PhaseOne,
    PhaseTwo,
    PhaseThree,
    PhaseFour,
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

#[derive(Debug, Serialize)]
pub struct PhaseStart {
    pub phase: u8,
    pub boundary: u32,
    pub entry_hp: u32,
    pub slot: u32,
    pub kind: hunt::Pattern,
}

#[derive(Default, Debug, Serialize)]
pub struct Marks {
    #[serde(skip)]
    pub land_seed: Option<u32>,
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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub phases: Vec<PhaseStart>,
    #[serde(skip)]
    pub subjects: Vec<(Event, u8)>,
}

impl Marks {
    fn phase(&self, phase: u8) -> Option<u32> {
        self.phases
            .iter()
            .find(|p| p.phase == phase)
            .map(|p| p.boundary)
    }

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
            Event::PhaseOne => self.phase(1),
            Event::PhaseTwo => self.phase(2),
            Event::PhaseThree => self.phase(3),
            Event::PhaseFour => self.phase(4),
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
            if let Some(rotation) = state.boss.rotation
                && state.tick == rotation.since + 1
            {
                self.phases.push(PhaseStart {
                    phase: rotation.phase,
                    boundary: t,
                    entry_hp: rotation.entry_hp,
                    slot: cast.index,
                    kind: action.kind,
                });
            }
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
    pub recording: Recording,
    pub placement: Option<Placement>,
    pub marks: Marks,
    pub stage: Stage,
    resume: bool,
}

fn guide(source: &Source) -> Result<Recording> {
    let brief = match source {
        Source::Recording(file) => {
            return Ok(Recording::read(&bytes(file, MAX_WORLD_SAVE)?)?);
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
    Ok(Recording::Local(trial.save))
}

impl Take {
    pub fn load(source: &Source) -> Result<Self> {
        Self::from_recording(guide(source)?, false)
    }

    pub fn expedition(source: &Source) -> Result<Self> {
        let recording = guide(source)?;
        let mut take = Self::from_recording(recording, true)?;
        take.resume &= matches!(source, Source::Recording(_));
        Ok(take)
    }

    #[cfg(test)]
    pub(super) fn index(tape: Save) -> Result<Self> {
        Self::scan(tape, false)
    }
    #[cfg(test)]
    pub(super) fn scan(tape: Save, route: bool) -> Result<Self> {
        Self::from_recording(Recording::Local(tape), route)
    }

    pub fn local(&self) -> &Save {
        self.recording.local()
    }

    pub fn from_recording(recording: Recording, route: bool) -> Result<Self> {
        let placement = match &recording {
            Recording::Local(local) => {
                local.verify().map_err(anyhow::Error::msg)?;
                None
            }
            Recording::Placed(save) => {
                let world = save.verify().map_err(anyhow::Error::msg)?;
                Some(Placement {
                    anchor: world.anchor(),
                    first_tick: world.first_tick(),
                })
            }
        };
        let tape = recording.local();
        if route {
            taktvale_bellback::journey::extents(&tape.mission)?;
        }
        let mut trip = Journal::new(tape.mission.clone()).map_err(|e| anyhow!(e))?;
        let mut marks = Marks {
            land_seed: route.then_some(tape.mission.land.seed),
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
        ensure!(&trip.save() == tape, "Expedition replay diverged");
        Ok(Self {
            recording,
            placement,
            marks,
            stage: trip.game().state().stage,
            resume: !trip.game().finished(),
        })
    }

    pub fn opening(&self, resume: bool) -> Option<u32> {
        if self.marks.route.is_some() {
            return Some(if resume && self.resume {
                self.local().tick
            } else {
                0
            });
        }
        if resume && self.stage == Stage::Encounter {
            Some(self.local().tick)
        } else {
            self.marks.entry
        }
    }

    pub fn capture(&self, local: Save) -> Result<Recording> {
        ensure!(
            local.mission == self.local().mission,
            "Changed the source mission"
        );
        match self.placement {
            None => Ok(Recording::Local(local)),
            Some(place) => {
                let journal = local.verify().map_err(anyhow::Error::msg)?;
                Ok(Recording::capture(journal, Some(place))?)
            }
        }
    }

    pub fn identity(&self) -> Value {
        let tape = self.local();
        let mut id = json!({"boundaries":self.marks,"expedition_end":tape.tick,"stage":self.stage,
            "mission":tape.source,"state":tape.state,"trace":tape.trace});
        describe_world(&mut id, &self.recording);
        id
    }

    pub fn describe_boundary(&self, record: &mut Value, tick: u32) {
        if let Some(place) = self.placement {
            // The replay clock was checked on input. A playback extension
            // must have passed the same guard before reaching this boundary.
            record["world_tick"] = json!((place.first_tick.0 + u64::from(tick)).to_string());
        }
    }
}

pub fn describe_world(value: &mut Value, recording: &Recording) {
    if let Recording::Placed(world) = recording {
        value["world"] = world.summary();
    }
}

pub struct Playback {
    pub trip: Journal,
    pub placement: Option<Placement>,
    pub models: Encounter,
    pub impact: crate::impact::Track,
    pub pickups: taktvale_bellback::journey::pickup::Pickups,
    pub checks: Vec<Check>,
    pub events: Option<hunt::Events>,
    pub activity: frontier::Events,
    pub physics_impact: crate::impact::Style,
    pub physics_guardian: Option<crate::motion::Score>,
    pub physics: Option<taktvale_bellback::battle::physics::Ensemble>,
}

impl Playback {
    pub fn new(take: &Take) -> Result<Self> {
        Ok(Self {
            placement: take.placement,
            trip: Journal::new(take.local().mission.clone()).map_err(|e| anyhow!(e))?,
            models: Encounter::default(),
            impact: Default::default(),
            pickups: Default::default(),
            checks: Vec::new(),
            events: None,
            activity: frontier::Events::default(),
            physics: None,
            physics_impact: Default::default(),
            physics_guardian: None,
        })
    }

    pub fn boundary(&self) -> u32 {
        self.trip.game().state().tick
    }

    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub fn stamp(&self) -> [u8; 32] {
        let game = self.trip.game();
        self.placement
            .map_or_else(|| frontier::crew::stamp(game), |place| place.stamp(game))
    }

    pub fn advance(&mut self, commands: frontier::Commands) -> Result<()> {
        if let Some(place) = self.placement {
            ensure!(
                place
                    .first_tick
                    .0
                    .checked_add(u64::from(self.boundary()) + 1)
                    .is_some(),
                "world_tick_overflow"
            );
        }
        let before = *self.trip.game().hunt().state();
        let (mut events, checks) = self.trip.inspect(commands).map_err(|e| anyhow!(e))?;
        if events.combat.is_some() {
            let hunt = self.trip.game().hunt();
            self.models.advance(&before, hunt, &checks);
            self.impact.advance(&before, hunt, &checks);
        }
        if let Some(sim) = &mut self.physics {
            let game = self.trip.game();
            if game.state().stage == Stage::Encounter {
                let guardian_lag = self.impact.guardian_lag(self.physics_impact);
                let guardian = self
                    .physics_guardian
                    .as_ref()
                    .and_then(|s| s.sample(game, guardian_lag))
                    .map(|s| s.offset)
                    .unwrap_or_default();
                sim.advance(
                    &self.models,
                    game.hunt(),
                    game.state().tick,
                    taktvale_bellback::battle::models::Presentation {
                        guardian,
                        guardian_lag,
                        fighters: self.impact.sample(self.physics_impact),
                        ..Default::default()
                    },
                )?;
            } else {
                sim.reset();
            }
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
            let mut next = Self::new(take)?;
            next.physics = self.physics.take();
            next.physics_impact = self.physics_impact;
            next.physics_guardian = self.physics_guardian.take();
            if let Some(sim) = &mut next.physics {
                sim.reset()
            }
            *self = next;
        }
        while self.boundary() < t {
            self.advance(take.local().at(self.boundary()).map_err(|e| anyhow!(e))?)?;
        }
        ensure!(
            take.marks.route.is_some() || self.trip.game().state().stage == Stage::Encounter,
            "Expected a fight at boundary {t}"
        );
        Ok(())
    }
}
