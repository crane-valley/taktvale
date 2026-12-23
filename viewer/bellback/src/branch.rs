//! One seat can take over a recorded boundary. Recompute the other
//! three commands from the new state, including on every tick of a held key.
use super::{Playback, Take, bytes, digest, take::Event};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use taktvale_action::{
    frontier::{Button, Input, Save, Stage, crew::Recording},
    hunt,
};

/// The fixed trail mesh ends 32 m beyond the route. Reserve space for the
/// camera and one full movement step. Never rewrite a recorded or scripted row.
pub fn steer(
    game: &taktvale_action::frontier::Game,
    seat: usize,
    mut input: Input,
) -> Result<Input> {
    if matches!(game.state().stage, Stage::Explore | Stage::Return)
        && (input.x != 0 || input.z != 0)
    {
        use taktvale_action::frontier::M;
        let [lo, hi] = taktvale_bellback::journey::extents(game.mission())?;
        let at = game.state().team[seat].at;
        for (i, axis) in [&mut input.x, &mut input.z].into_iter().enumerate() {
            if (*axis < 0 && at[i] <= (lo[i] - 15) * M) || (*axis > 0 && at[i] >= (hi[i] + 15) * M)
            {
                *axis = 0;
            }
        }
    }
    Ok(input)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    event: Event,
    shift: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Step {
    ticks: u32,
    input: Input,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Finish {
    Pause,
    Party,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Script {
    version: u8,
    seat: usize,
    from: Anchor,
    steps: Vec<Step>,
    finish: Finish,
}

impl Script {
    fn resolve(&self, take: &Take) -> Result<(u32, u32)> {
        let anchor = take
            .marks
            .at(self.from.event)
            .context("Anchor event missing in the recording")?;
        let start = anchor
            .checked_add_signed(self.from.shift)
            .context("Invalid anchor offset")?;
        Ok((anchor, start))
    }

    #[cfg(test)]
    fn parse(data: &[u8]) -> Result<Self> {
        Self::read(data, false)
    }

    fn read(data: &[u8], expedition: bool) -> Result<Self> {
        ensure!(data.len() <= 16384, "The input plan exceeds 16 KiB");
        let s: Self = serde_json::from_slice(data)?;
        ensure!(
            s.version == 1 && s.seat < 4 && s.from.shift.unsigned_abs() <= 3600,
            "Expected version 1, seat 0 to 3 and an offset within one minute"
        );
        ensure!(
            (1..=128).contains(&s.steps.len()),
            "Expected 1 to 128 input spans"
        );
        let mut n = 0;
        for step in &s.steps {
            ensure!(
                (1..=3600).contains(&step.ticks)
                    && step.input.valid()
                    && (expedition || !matches!(step.input.button, Button::Use | Button::Eat)),
                "Invalid input span for this stage"
            );
            n += step.ticks;
        }
        ensure!(n <= 3600, "Take over for at most one minute per plan");
        Ok(s)
    }
}

/// A party plan keeps the reference clock even if another seat changes the fight.
pub struct Orders {
    first: u32,
    moves: Vec<Input>,
}
impl Orders {
    pub fn read(take: &Take, seat: usize, data: &[u8]) -> Result<Self> {
        let (player, plan) = Self::assigned(take, data)?;
        ensure!(player == seat, "Expected a party plan for this seat");
        Ok(plan)
    }
    pub(crate) fn assigned(take: &Take, data: &[u8]) -> Result<(usize, Self)> {
        let script = Script::read(data, take.marks.route.is_some())?;
        ensure!(
            matches!(script.finish, Finish::Party),
            "Expected a plan with finish set to party"
        );
        let (_, first) = script.resolve(take)?;
        ensure!(
            take.marks.visible(first) && first < take.local().mission.ticks,
            "Plan starts outside the recorded stage"
        );
        let moves = script
            .steps
            .into_iter()
            .flat_map(|step| std::iter::repeat_n(step.input, step.ticks as usize))
            .collect();
        Ok((script.seat, Self { first, moves }))
    }
    pub fn input(&self, tick: u32) -> Option<Input> {
        self.moves
            .get(tick.checked_sub(self.first)? as usize)
            .copied()
    }
}

#[derive(Default, serde::Serialize)]
struct Actions {
    gathered: u32,
    forged: u32,
    built: u32,
    ate: u32,
    reached: u32,
    delivered: u32,
    other: u32,
    blocked: u32,
}

impl Actions {
    fn record(&mut self, play: &Playback, seat: usize) {
        use taktvale_action::frontier::Effect;
        self.blocked += u32::from(play.activity.blocked[seat].is_some());
        for a in play
            .activity
            .actions
            .iter()
            .filter(|a| a.slot as usize == seat)
        {
            let count = match a.effect {
                Effect::Gathered => &mut self.gathered,
                Effect::Forged => &mut self.forged,
                Effect::Built => &mut self.built,
                Effect::Ate => &mut self.ate,
                Effect::Reached => &mut self.reached,
                Effect::Delivered => &mut self.delivered,
                _ => &mut self.other,
            };
            *count += 1;
        }
    }
}

pub(crate) struct Control {
    pub start: u32,
    pub seat: usize,
    prefix_trace: String,
    controlled: u32,
    expedition: bool,
    interactions: Actions,
    seen: [u32; 4],
    dealt: u32,
    received: u32,
}

impl Control {
    pub fn begin(play: &Playback, seat: usize, expedition: bool) -> Result<Self> {
        ensure!(
            seat < 4
                && !play.trip.game().finished()
                && (expedition || play.trip.game().state().stage == Stage::Encounter),
            "Choose an active boundary of this stage"
        );
        Ok(Self {
            start: play.boundary(),
            seat,
            prefix_trace: play.trip.game().trace(),
            controlled: 0,
            expedition,
            interactions: Actions::default(),
            seen: [0; 4],
            dealt: 0,
            received: 0,
        })
    }
    pub fn active(&self, play: &Playback) -> bool {
        let game = play.trip.game();
        (self.expedition || game.state().stage == Stage::Encounter) && !game.finished()
    }
    pub fn turn(&mut self, play: &mut Playback, input: Option<Input>) -> Result<()> {
        ensure!(
            self.active(play),
            "Control ended at boundary {}",
            play.boundary()
        );
        let game = play.trip.game();
        let combat = game.state().stage == Stage::Encounter;
        let mut row = if self.expedition {
            game.scripted()
        } else {
            game.agents()
        };
        if let Some(intent) = input {
            row[self.seat] = intent;
        }
        play.advance(row)?;
        if input.is_some() {
            self.controlled += 1;
            if !combat {
                self.interactions.record(play, self.seat);
                return Ok(());
            }
            let e = play.events.as_ref().context("Missing combat events")?;
            match e.starts[self.seat] {
                Some(hunt::Button::Light) => self.seen[0] += 1,
                Some(hunt::Button::Heavy) => self.seen[1] += 1,
                Some(hunt::Button::Dodge) => self.seen[2] += 1,
                Some(hunt::Button::Jump) => self.seen[3] += 1,
                _ => {}
            }
            for strike in &e.strikes {
                if usize::from(strike.attacker) == self.seat {
                    self.dealt += u32::from(strike.damage);
                }
                if usize::from(strike.target) == self.seat {
                    self.received += u32::from(strike.damage);
                }
            }
        }
        Ok(())
    }

    pub fn complete(&mut self, play: &mut Playback) -> Result<()> {
        while self.active(play) {
            self.turn(play, None)?;
        }
        while !play.trip.game().finished() {
            ensure!(
                play.trip.game().state().stage == Stage::Return,
                "Unexpected phase after combat"
            );
            play.advance(play.trip.game().agents())?;
        }
        Ok(())
    }

    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub fn save_live(
        &mut self,
        original: &Take,
        play: &mut Playback,
        file: &mut File,
    ) -> Result<Value> {
        let finish = if !self.expedition && play.trip.game().state().stage == Stage::Return {
            self.complete(play)
        } else {
            Ok(())
        };
        // Automatic travel can reach the world clock limit after a successful fight.
        // Preserve all admitted inputs before reporting that the return was cut short.
        let (report, data) = self.result(original, play)?;
        write(file, &data)?;
        finish?;
        Ok(report)
    }

    pub fn result(&self, original: &Take, play: &Playback) -> Result<(Value, Vec<u8>)> {
        let save = play.trip.save();
        let shared = original.local().tick.min(save.tick);
        let first_difference = (0..4)
            .filter_map(|i| {
                original.local().lanes[i]
                    .bytes()
                    .zip(save.lanes[i].bytes())
                    .position(|(a, b)| a != b)
            })
            .min()
            .map(|i| i as u32);
        ensure!(
            shared >= self.start
                && first_difference.is_none_or(|t| t >= self.start)
                && original.local().mission == save.mission,
            "Recorded prefix changed"
        );
        ensure!(
            original.placement == play.placement,
            "Playback changed placement"
        );
        let recording = original.capture(save)?;
        let data = serde_json::to_vec(&recording)?;
        let verified = Recording::read(&data)?.restore()?;
        ensure!(verified.recording()? == recording, "Branch does not replay");
        let save = recording.local();
        let game = verified.game();
        let end = game.state();
        let fight = game.hunt().state();
        let mut report = json!({
            "version":1,"original_trace":original.local().trace,"source":save.source,
            "start":self.start,"prefix_trace":self.prefix_trace,"first_changed_input":first_difference,
            "compared_inputs":shared,"seat":self.seat,
            "manual":{"inputs":self.controlled,"accepted":{
                "light":self.seen[0],"heavy":self.seen[1],"dodge":self.seen[2],"jump":self.seen[3]},
                "dealt":self.dealt,"received":self.received},
            "end":{"boundary":save.tick,"stage":end.stage,"finished":game.finished(),
                "guardian_hp":fight.boss.hp,"hp":fight.members.map(|m|m.hp),
                "rewards":fight.members.map(|m|m.rewards),"camp":end.camp,
                "progress":end.progress,"state":save.state,"trace":save.trace},
            "save_sha256":digest(&data)
        });
        if self.expedition {
            report["manual"]["interactions"] = json!(self.interactions);
        }
        crate::take::describe_world(&mut report, &recording);
        Ok((report, data))
    }
}

pub fn write(file: &mut File, data: &[u8]) -> Result<()> {
    file.write_all(data)?;
    file.flush()?;
    Ok(())
}

fn at(save: &Save, target: u32, seat: usize) -> Result<Value> {
    use taktvale_action::frontier::Journal;
    if target > save.tick {
        return Ok(Value::Null);
    }
    let mut trip = Journal::new(save.mission.clone()).map_err(anyhow::Error::msg)?;
    let mut checks = Vec::new();
    let mut actions = Vec::new();
    for step in 0..target {
        let row = save.at(step).map_err(anyhow::Error::msg)?;
        if step + 1 == target {
            let (activity, strikes) = trip.inspect(row).map_err(anyhow::Error::msg)?;
            checks = strikes;
            actions = activity.actions;
        } else {
            trip.step(row).map_err(anyhow::Error::msg)?;
        }
    }
    let hunt = trip.game().hunt().state();
    let state = trip.game().state();
    Ok(
        json!({"stage":trip.game().state().stage,"guardian_hp":hunt.boss.hp,
        "hp":hunt.members[seat].hp,"checks":checks,
        "traveler":state.team[seat],"actions":actions,"camp":state.camp,
        "evading_until":hunt.members[seat].dodge_until,"hunt_boundary":hunt.tick}),
    )
}

fn simulate(take: &Take, script: Script) -> Result<(Value, Vec<u8>)> {
    let (anchor, start) = script.resolve(take)?;
    let mut play = Playback::new(take)?;
    play.seek(take, start)?;
    let mut control = Control::begin(&play, script.seat, take.marks.route.is_some())?;
    for step in script.steps {
        for _ in 0..step.ticks {
            control.turn(&mut play, Some(step.input))?;
        }
    }
    if matches!(script.finish, Finish::Party) {
        control.complete(&mut play)?;
    }
    let (mut result, data) = control.result(take, &play)?;
    result["anchor"] = json!({"event":script.from.event,"boundary":anchor,
        "original":at(take.local(),anchor,script.seat)?,
        "branch":at(&play.trip.save(),anchor,script.seat)?});
    Ok((result, data))
}

pub(crate) fn run(take: &Take, script: &str, output: &Path) -> Result<Value> {
    let (report, data) = simulate(
        take,
        Script::read(&bytes(script, 16384)?, take.marks.route.is_some())?,
    )?;
    write(&mut File::create_new(output)?, &data)?;
    Ok(report)
}

mod extract;
pub use extract::extract;
pub mod pair;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    const EVADE: &str = include_str!("../examples/evade.json");
    const COMMIT: &str = include_str!("../examples/commit.json");

    #[test]
    fn wait_at_driftwood_then_use_it_and_hand_back_the_trip() -> Result<()> {
        let take = Take::expedition(&Source::Sample)?;
        let data = include_bytes!("../examples/harvest.json");
        assert!(Script::parse(data).is_err());
        let (report, bytes) = simulate(&take, Script::read(data, true)?)?;
        assert_eq!(report["first_changed_input"], 136);
        assert_eq!(report["anchor"]["original"]["camp"]["timber"], 2);
        assert_eq!(report["anchor"]["branch"]["camp"]["timber"], 0);
        assert_eq!(report["anchor"]["branch"]["actions"][0]["slot"], 1);
        assert_eq!(report["manual"]["interactions"]["gathered"], 1);
        let changed = Take::scan(Save::read(&bytes).map_err(anyhow::Error::msg)?, true)?;
        assert_eq!(changed.marks.at(Event::Forge), Some(402));
        assert_eq!(changed.marks.at(Event::Delivery), Some(1624));
        assert_eq!(changed.opening(true), Some(0));
        assert_eq!(changed.stage, Stage::Won);
        let mut prefix = Playback::new(&changed)?;
        prefix.seek(&changed, 160)?;
        let resumed = Take::scan(prefix.trip.save(), true)?;
        assert_eq!(resumed.opening(true), Some(160));
        let mut control = Control::begin(&prefix, 0, true)?;
        control.turn(
            &mut prefix,
            Some(Input {
                button: Button::Use,
                ..Default::default()
            }),
        )?;
        control.complete(&mut prefix)?;
        assert_eq!(&prefix.trip.save(), changed.local());
        assert!(control.turn(&mut prefix, None).is_err());
        Ok(())
    }

    #[test]
    fn walking_away_from_the_route_stops_at_the_render_margin_and_can_turn_back() -> Result<()> {
        let take = Take::expedition(&Source::Sample)?;
        let mut play = Playback::new(&take)?;
        let west = Input {
            x: -1,
            ..Default::default()
        };
        let east = Input {
            x: 1,
            ..Default::default()
        };
        for _ in 0..320 {
            let bounded = steer(play.trip.game(), 0, west)?;
            play.advance([
                bounded,
                Input::default(),
                Input::default(),
                Input::default(),
            ])?;
            taktvale_bellback::journey::Trip::new(play.trip.game(), 0)?.visible()?;
            if bounded.x == 0 {
                assert_eq!(steer(play.trip.game(), 0, east)?, east);
                let along = Input {
                    x: -1,
                    z: 1,
                    button: Button::Eat,
                };
                assert_eq!(steer(play.trip.game(), 0, along)?, Input { x: 0, ..along });
                return Ok(());
            }
        }
        anyhow::bail!("Expected to reach the west edge")
    }

    #[test]
    fn one_earlier_button_changes_the_same_incoming_strike() -> Result<()> {
        let take = Take::load(&Source::Sample)?;
        let (short, a) = simulate(&take, Script::parse(EVADE.as_bytes())?)?;
        let (long, b) = simulate(&take, Script::parse(COMMIT.as_bytes())?)?;
        let read = |data: &[u8]| Save::read(data).map_err(anyhow::Error::msg);
        let (a, b) = (read(&a)?, read(&b)?);
        assert_eq!(short["prefix_trace"], long["prefix_trace"]);
        assert_eq!(short["first_changed_input"], 954);
        assert_eq!(long["first_changed_input"], 955);
        assert_eq!(short["manual"]["accepted"]["dodge"], 1);
        assert_eq!(long["manual"]["accepted"]["dodge"], 0);
        assert_eq!(short["manual"]["received"], 0);
        assert_eq!(long["manual"]["received"], 24);
        assert_eq!(short["anchor"]["boundary"], 1020);
        assert_eq!(short["anchor"]["original"], long["anchor"]["original"]);
        assert_eq!(short["anchor"]["branch"]["checks"][3]["result"], "dodged");
        assert_eq!(long["anchor"]["branch"]["checks"][3]["result"], "hit");
        assert_eq!(short["anchor"]["branch"]["hp"], 100);
        assert_eq!(long["anchor"]["branch"]["hp"], 76);
        assert_eq!(short["end"]["boundary"], 1635);
        assert_eq!(long["end"]["boundary"], 1624);
        for run in [&a, &b] {
            let final_state = run.verify().map_err(anyhow::Error::msg)?;
            assert_eq!(final_state.game().state().stage, Stage::Won);
            for i in 0..4 {
                assert_eq!(&run.lanes[i][..954], &take.local().lanes[i][..954]);
                assert_eq!(final_state.game().hunt().state().members[i].rewards, 1);
            }
        }
        let changes: Vec<_> = (954..1027).filter(|&i| a.at(i) != b.at(i)).collect();
        assert_eq!(changes, [954]);
        Ok(())
    }

    #[test]
    fn a_paused_fork_resumes_without_a_copy_of_the_future() -> Result<()> {
        let take = Take::load(&Source::Sample)?;
        let plan = EVADE.replace("\"party\"", "\"pause\"");
        let (_, short) = simulate(&take, Script::parse(plan.as_bytes())?)?;
        let paused = Take::index(Save::read(&short).map_err(anyhow::Error::msg)?)?;
        assert_eq!(paused.local().tick, 1027);
        assert_eq!(paused.marks.last, Some(1027));
        assert!(paused.marks.hurt.is_none());
        let mut play = Playback::new(&paused)?;
        play.seek(&paused, 1027)?;
        let mut c = Control::begin(&play, 3, false)?;
        c.complete(&mut play)?;
        let (_, resumed) = c.result(&paused, &play)?;
        let (_, direct) = simulate(&take, Script::parse(EVADE.as_bytes())?)?;
        assert_eq!(direct, resumed);
        assert!(Control::begin(&play, 0, false).is_err());
        let (report, early) = simulate(&take, Script::parse(plan.replace("61", "1").as_bytes())?)?;
        assert!(early.len() < short.len());
        assert_eq!(report["anchor"]["branch"], Value::Null);
        Ok(())
    }

    #[test]
    fn reject_unavailable_boundaries_and_partial_spans() -> Result<()> {
        let v: Value = serde_json::from_str(EVADE)?;
        for (pointer, bad) in [
            ("/steps/1/ticks", json!(0)),
            ("/steps/1/ticks", json!(3600)),
            ("/steps/0/input/x", json!(-2)),
            ("/steps/0/input/button", json!("eat")),
            ("/seat", json!(4)),
            ("/from/shift", json!(-3601)),
            ("/steps", json!([])),
            ("/version", json!(0)),
        ] {
            let mut item = v.clone();
            *item.pointer_mut(pointer).unwrap() = bad;
            assert!(
                Script::parse(&serde_json::to_vec(&item)?).is_err(),
                "{pointer}"
            );
        }
        let take = Take::load(&Source::Sample)?;
        for offset in ["-120", "336", "337"] {
            let plan = EVADE.replace("-66", offset);
            assert!(simulate(&take, Script::parse(plan.as_bytes())?).is_err());
        }
        Ok(())
    }
}
