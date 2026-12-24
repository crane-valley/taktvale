use super::*;
use frontier::{
    Commands, Events, Game, Journal, Mission, Save, Stage, compose,
    crew::{Placement, Recording},
    world::WorldSave,
};

pub(super) struct Expedition {
    game: Game,
    tape: Option<Save>,
    placement: Option<Placement>,
    checkpoint: bool,
}

impl Expedition {
    fn next(&self, game: &Game) -> Result<Commands, &'static str> {
        match &self.tape {
            None => Ok(game.scripted()),
            Some(save) => save.at(game.state().tick),
        }
    }
}

impl store::Source for Expedition {
    type Prefix = Recording;

    fn prefix(self, through: u32) -> Result<Self::Prefix, Fault> {
        let mut log = Journal::new(self.game.mission().clone()).map_err(Fault::new)?;
        for _ in 0..through {
            if log.game().finished()
                || self
                    .tape
                    .as_ref()
                    .is_some_and(|s| s.tick == log.game().state().tick)
            {
                return Err(store::missing(log.game().state().tick + 1));
            }
            log.step(self.next(log.game()).map_err(Fault::new)?)
                .map_err(Fault::new)?;
        }
        Recording::capture(log, self.placement).map_err(|_| Fault::new("invalid_recording"))
    }
}

impl Replay for Expedition {
    type Input = Commands;
    type Events = Events;
    const GAME: &'static str = "emberford";
    const POSITION: &'static str = "tick";
    const MAX: u32 = frontier::MAX_TICKS;
    const SAMPLE: (&'static str, &'static str) = ("mission", frontier::SAMPLE);

    fn open(kind: &str, source: &Value) -> Result<Self, Fault> {
        let bytes = serde_json::to_vec(source).unwrap();
        let mut placement = None;
        let (mission, tape) = match kind {
            "mission" => (Mission::read(&bytes).map_err(Fault::new)?, None),
            "brief" => {
                if bytes.len() > compose::MAX_BRIEF {
                    return Err(Fault::new("input_limit"));
                }
                let brief: compose::Brief =
                    super::super::decode(&bytes, "invalid_expedition_brief")?;
                if serde_json::to_vec(&brief.sheet).unwrap().len() > compose::MAX_BYTES {
                    return Err(Fault::new("input_limit"));
                }
                let guide =
                    compose::compose(brief.mission, &brief.sheet).map_err(|problem| Fault {
                        detail: Some(Box::new(json!(problem))),
                        ..Fault::new(problem.code)
                    })?;
                (guide.save.mission.clone(), Some(guide.save))
            }
            "save" => {
                let save = Save::read(&bytes).map_err(Fault::new)?;
                // A short inspection cannot vouch for the unchecked suffix of a journal.
                save.verify().map_err(Fault::new)?;
                (save.mission.clone(), Some(save))
            }
            "world_save" => {
                let save = WorldSave::read(&bytes).map_err(Fault::new)?;
                let world = save.verify().map_err(Fault::new)?;
                placement = Some(Placement {
                    anchor: world.anchor(),
                    first_tick: world.first_tick(),
                });
                (
                    world.game().mission().clone(),
                    Some(save.expedition().clone()),
                )
            }
            _ => return Err(Fault::new("unsupported_source")),
        };
        Ok(Self {
            game: Game::new(mission).map_err(Fault::new)?,
            tape,
            placement,
            checkpoint: matches!(kind, "save" | "world_save"),
        })
    }
    fn placement(&self) -> Option<Value> {
        self.placement.map(|p| {
            let first = p.first_tick.0;
            let origin = p.anchor.origin();
            let anchor = json!({"region":origin.region(),"local":origin.local()});
            // Full verification checked the final tick. Every inspected prefix is earlier.
            let world = first + u64::from(self.game.state().tick);
            json!({"anchor":anchor,"first_tick":first.to_string(),"world_tick":world.to_string()})
        })
    }
    fn rules(&self) -> u16 {
        self.game.mission().rules.into()
    }
    fn content(&self) -> String {
        self.game.mission().digest()
    }
    fn finished(&self) -> bool {
        self.tape.as_ref().map_or_else(
            || self.game.finished(),
            |s| self.game.state().tick == s.tick,
        )
    }
    fn advance(&mut self) -> Result<(Commands, Events), &'static str> {
        let input = self.next(&self.game)?;
        Ok((input, self.game.step(input)?))
    }
    fn same_state(&self, other: &Self) -> bool {
        self.game.same_replay_state(&other.game)
    }
    fn state(&self) -> String {
        self.game.digest()
    }
    fn trace(&self) -> String {
        self.game.trace()
    }
    fn view(&self) -> Value {
        super::super::frontier::boundary(&self.game)
    }
    fn outcome(&self) -> (&'static str, u8) {
        if self.checkpoint {
            return ("verified_checkpoint", 0);
        }
        let stage = self.game.state().stage;
        let name = match stage {
            Stage::Won => "won",
            Stage::Frozen => "frozen",
            _ => "unfinished",
        };
        (name, super::super::frontier::outcome(stage))
    }
    fn verified_inputs(&self) -> u32 {
        self.tape.as_ref().map_or(0, |s| s.tick)
    }
}
