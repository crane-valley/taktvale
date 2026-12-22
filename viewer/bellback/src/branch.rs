//! One seat can take over any recorded combat boundary. Recompute the other
//! three commands from the new state, including on every tick of a held key.
use super::{Playback, Take, bytes, digest, take::Event};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use taktvale_action::{
    frontier::{Button, Input, Save, Stage},
    hunt,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    event: Event,
    shift: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    ticks: u32,
    input: Input,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Finish {
    Pause,
    Party,
}

#[derive(Deserialize)]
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

    fn parse(data: &[u8]) -> Result<Self> {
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
                    && !matches!(step.input.button, Button::Use | Button::Eat),
                "Invalid combat input span"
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
        let script = Script::parse(data)?;
        ensure!(
            script.seat == seat && matches!(script.finish, Finish::Party),
            "Expected a party plan for this seat with finish set to party"
        );
        let (_, first) = script.resolve(take)?;
        ensure!(
            take.marks.contains(first),
            "Plan starts outside the recorded encounter"
        );
        let moves = script
            .steps
            .into_iter()
            .flat_map(|step| std::iter::repeat_n(step.input, step.ticks as usize))
            .collect();
        Ok(Self { first, moves })
    }
    pub fn input(&self, tick: u32) -> Option<Input> {
        self.moves
            .get(tick.checked_sub(self.first)? as usize)
            .copied()
    }
}

pub(crate) struct Control {
    pub start: u32,
    pub seat: usize,
    prefix_trace: String,
    controlled: u32,
    seen: [u32; 4],
    dealt: u32,
    received: u32,
}

impl Control {
    pub fn begin(play: &Playback, seat: usize) -> Result<Self> {
        ensure!(
            seat < 4 && Self::active(play),
            "Expected an active encounter boundary"
        );
        Ok(Self {
            start: play.boundary(),
            seat,
            prefix_trace: play.trip.game().trace(),
            controlled: 0,
            seen: [0; 4],
            dealt: 0,
            received: 0,
        })
    }
    pub fn active(play: &Playback) -> bool {
        let game = play.trip.game();
        game.state().stage == Stage::Encounter && !game.finished()
    }
    pub fn turn(&mut self, play: &mut Playback, input: Option<Input>) -> Result<()> {
        ensure!(
            Self::active(play),
            "Encounter ended at boundary {}",
            play.boundary()
        );
        let mut row = play.trip.game().agents();
        if let Some(intent) = input {
            row[self.seat] = intent;
        }
        play.advance(row)?;
        if input.is_some() {
            self.controlled += 1;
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
        while Self::active(play) {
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

    pub fn result(&self, original: &Take, play: &Playback) -> Result<(Value, Vec<u8>)> {
        let save = play.trip.save();
        let shared = original.tape.tick.min(save.tick);
        let first_difference = (0..4)
            .filter_map(|i| {
                original.tape.lanes[i]
                    .bytes()
                    .zip(save.lanes[i].bytes())
                    .position(|(a, b)| a != b)
            })
            .min()
            .map(|i| i as u32);
        ensure!(
            shared >= self.start
                && first_difference.is_none_or(|t| t >= self.start)
                && original.tape.mission == save.mission,
            "Recorded prefix changed"
        );
        let data = serde_json::to_vec(&save)?;
        let verified = Save::read(&data)
            .map_err(anyhow::Error::msg)?
            .verify()
            .map_err(anyhow::Error::msg)?;
        ensure!(verified.save() == save, "Branch does not replay");
        let game = verified.game();
        let end = game.state();
        let fight = game.hunt().state();
        let report = json!({
            "version":1,"original_trace":original.tape.trace,"source":save.source,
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
    for step in 0..target {
        let row = save.at(step).map_err(anyhow::Error::msg)?;
        if step + 1 == target {
            (_, checks) = trip.inspect(row).map_err(anyhow::Error::msg)?;
        } else {
            trip.step(row).map_err(anyhow::Error::msg)?;
        }
    }
    let hunt = trip.game().hunt().state();
    Ok(
        json!({"stage":trip.game().state().stage,"guardian_hp":hunt.boss.hp,
        "hp":hunt.members[seat].hp,"checks":checks,
        "evading_until":hunt.members[seat].dodge_until,"hunt_boundary":hunt.tick}),
    )
}

fn simulate(take: &Take, script: Script) -> Result<(Value, Vec<u8>)> {
    let (anchor, start) = script.resolve(take)?;
    let mut play = Playback::new(take)?;
    play.seek(take, start)?;
    let mut control = Control::begin(&play, script.seat)?;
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
        "original":at(&take.tape,anchor,script.seat)?,
        "branch":at(&play.trip.save(),anchor,script.seat)?});
    Ok((result, data))
}

pub(crate) fn run(take: &Take, script: &str, output: &Path) -> Result<Value> {
    let (report, data) = simulate(take, Script::parse(&bytes(script, 16384)?)?)?;
    write(&mut File::create_new(output)?, &data)?;
    Ok(report)
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub mod pair;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    const EVADE: &str = include_str!("../examples/evade.json");
    const COMMIT: &str = include_str!("../examples/commit.json");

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
        assert_eq!(short["end"]["boundary"], 1645);
        assert_eq!(long["end"]["boundary"], 1623);
        for run in [&a, &b] {
            let final_state = run.verify().map_err(anyhow::Error::msg)?;
            assert_eq!(final_state.game().state().stage, Stage::Won);
            for i in 0..4 {
                assert_eq!(&run.lanes[i][..954], &take.tape.lanes[i][..954]);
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
        assert_eq!(paused.tape.tick, 1027);
        assert_eq!(paused.marks.last, Some(1027));
        assert!(paused.marks.hurt.is_none());
        let mut play = Playback::new(&paused)?;
        play.seek(&paused, 1027)?;
        let mut c = Control::begin(&play, 3)?;
        c.complete(&mut play)?;
        let (_, resumed) = c.result(&paused, &play)?;
        let (_, direct) = simulate(&take, Script::parse(EVADE.as_bytes())?)?;
        assert_eq!(direct, resumed);
        assert!(Control::begin(&play, 0).is_err());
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
