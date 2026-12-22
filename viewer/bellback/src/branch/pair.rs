//! Compare admitted commands and milestone times on a single source clock.
use super::*;

pub struct Variant {
    pub plan: Vec<u8>,
    pub data: Vec<u8>,
    pub take: Take,
    pub report: Value,
    pub at: u32,
    pub seat: usize,
    start: u32,
    turns: u32,
}
impl Variant {
    pub fn new(base: &Take, plan: Vec<u8>) -> Result<Self> {
        let trail = base.marks.route.is_some();
        let script = Script::read(&plan, trail)?;
        let seat = script.seat;
        let (at, start) = script.resolve(base)?;
        let turns = script.steps.iter().map(|s| s.ticks).sum();
        let (report, data) = simulate(base, script)?;
        let take = Take::from_recording(Recording::read(&data)?, trail)?;
        ensure!(
            trail || take.marks.contains(at),
            "The result does not include the comparison boundary"
        );
        Ok(Self {
            plan,
            data,
            take,
            report,
            at,
            seat,
            start,
            turns,
        })
    }
    pub fn compare(&self, other: &Self) -> Result<Value> {
        ensure!(
            self.start == other.start
                && self.seat == other.seat
                && self.at == other.at
                && self.turns == other.turns
                && self.take.placement == other.take.placement
                && self.report["original_trace"] == other.report["original_trace"]
                && self.report["source"] == other.report["source"]
                && self.report["prefix_trace"] == other.report["prefix_trace"],
            "Use the same source, seat, event boundary, start and span length"
        );
        let end = self.start + self.turns;
        let mut result = self.rows(other, self.start, end)?;
        let overlap = self.take.local().tick.min(other.take.local().tick);
        result["after"] = self.rows(other, end, overlap)?;
        result["unpaired"] = json!([
            self.take.local().tick - overlap,
            other.take.local().tick - overlap
        ]);
        Ok(result)
    }
    fn rows(&self, other: &Self, start: u32, end: u32) -> Result<Value> {
        let mut counts = [0u32; 4];
        let mut first = None;
        for t in start..end {
            let a = self.take.local().at(t).map_err(anyhow::Error::msg)?;
            let b = other.take.local().at(t).map_err(anyhow::Error::msg)?;
            for (seat, count) in counts.iter_mut().enumerate() {
                if a[seat] != b[seat] {
                    *count += 1;
                    first.get_or_insert_with(
                        || json!({"input":t,"seat":seat,"left":a[seat],"right":b[seat]}),
                    );
                }
            }
        }
        Ok(json!({"from":start,"until_exclusive":end,"different_by_seat":counts,"first":first}))
    }
}

pub struct Pair {
    pub left: Variant,
    pub right: Variant,
    pub boundary: u32,
    pub inputs: Value,
    pub milestones: Value,
}

impl Pair {
    pub fn read(base: &Take, a: &str, b: &str) -> Result<Self> {
        Self::new(base, bytes(a, 16384)?, bytes(b, 16384)?)
    }
    fn new(base: &Take, a: Vec<u8>, b: Vec<u8>) -> Result<Self> {
        let left = Variant::new(base, a)?;
        let right = Variant::new(base, b)?;
        let inputs = left.compare(&right)?;
        let boundary = left
            .at
            .min(left.take.local().tick)
            .min(right.take.local().tick);
        use Event::*;
        let mut milestones = Vec::new();
        for event in [
            Gather, Forge, Fire, Rally, Entry, Contact, Hurt, Defeat, Return, Delivery, Freeze, End,
        ] {
            let source = base.marks.at(event);
            let a = left.take.marks.at(event);
            let b = right.take.marks.at(event);
            if source.is_none() && a.is_none() && b.is_none() {
                continue;
            }
            let subject = |t: &Take| t.marks.route.as_ref()?.subject(event);
            let delta = a.zip(b).map(|(l, r)| i64::from(r) - i64::from(l));
            let mut row = json!({"event":event,"source":source,"left":a,"right":b,"delta":delta});
            if event.action() {
                row["subjects"] = json!({"source":subject(base),"left":subject(&left.take),"right":subject(&right.take)});
            }
            milestones.push(row);
        }
        Ok(Self {
            left,
            right,
            boundary,
            inputs,
            milestones: Value::Array(milestones),
        })
    }

    pub fn report(&self, source: &Take) -> Value {
        let details = |s: &Variant| json!({"plan_sha256":digest(&s.plan),"save_bytes":s.data.len(),"report":s.report});
        json!({"version":1,"take":source.identity(),"seat":self.left.seat,"anchor":self.left.at,
        "boundary":self.boundary,"inputs":self.inputs,"milestones":self.milestones,
        "left":details(&self.left),"right":details(&self.right)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    #[test]
    fn shared_clock_records_a_handoff_even_when_the_first_gather_time_is_identical() -> Result<()> {
        let base = Take::expedition(&Source::Sample)?;
        let left = include_bytes!("../../examples/gather.json");
        let right = include_bytes!("../../examples/harvest.json");
        let pair = Pair::new(&base, left.to_vec(), right.to_vec())?;
        assert_eq!(pair.left.take.recording, base.recording);
        let value = pair.report(&base);
        assert_eq!(value["anchor"], 137);
        assert_eq!(value["inputs"]["different_by_seat"], json!([25, 0, 0, 0]));
        assert_eq!(value["inputs"]["after"]["first"]["input"], 161);
        assert_eq!(value["inputs"]["unpaired"], json!([0, 0]));
        let milestones = pair.milestones.as_array().unwrap();
        let find = |k: &str| milestones.iter().find(|m| m["event"] == k).unwrap();
        assert_eq!(find("gather")["delta"], 0);
        assert_eq!(find("gather")["subjects"]["left"]["slot"], 0);
        assert_eq!(find("gather")["subjects"]["right"]["slot"], 1);
        assert_eq!(find("forge")["delta"], 24);
        assert_eq!(find("delivery")["delta"], 0);
        Ok(())
    }

    #[test]
    fn identical_local_inputs_in_different_worlds_are_not_a_pair() -> Result<()> {
        use taktvale_action::{
            frontier::crew::Placement,
            space3::{Position, WorldAnchor, WorldTick},
        };
        let plain = Take::expedition(&Source::Sample)?;
        let place = |x, tick| -> Result<Take> {
            let placement = Placement {
                anchor: WorldAnchor::new(Position::new([x, 0, 0]).unwrap()),
                first_tick: WorldTick(tick),
            };
            let trip = plain.local().verify().map_err(anyhow::Error::msg)?;
            Take::from_recording(Recording::capture(trip, Some(placement))?, true)
        };
        let first = 1_u64 << 53;
        let base = place(-1, first)?;
        let plan = include_bytes!("../../examples/harvest.json");
        let pair = Pair::new(
            &base,
            include_bytes!("../../examples/gather.json").to_vec(),
            plan.to_vec(),
        )?;
        assert_eq!(pair.left.take.recording, base.recording);
        assert_eq!(pair.right.report["first_changed_input"], 136);
        let updated = Recording::read(&pair.right.data)?;
        assert_eq!(updated, pair.right.take.recording);
        assert_eq!(
            pair.right.report["world"],
            pair.right.take.identity()["world"]
        );
        assert_eq!(pair.right.take.placement, base.placement);
        assert_ne!(
            pair.right.report["world"]["digest"],
            base.identity()["world"]["digest"]
        );
        for other in [place(0, first)?, place(-1, first + 1)?, plain] {
            let candidate = Variant::new(&other, plan.to_vec())?;
            assert_eq!(pair.right.take.local(), candidate.take.local());
            assert!(pair.right.compare(&candidate).is_err());
        }
        Ok(())
    }

    #[test]
    fn keep_an_early_stop_as_a_shorter_recording_without_inventing_the_missing_input() -> Result<()>
    {
        let take = Take::expedition(&Source::Sample)?;
        let script = |finish: &str| {
            serde_json::to_vec(&json!({
                "version":1,"seat":0,"from":{"event":"fire","shift":-10},
                "steps":[{"ticks":1,"input":{"x":0,"z":0,"button":"wait"}}],
                "finish":finish
            }))
            .unwrap()
        };
        let pair = Pair::new(&take, script("party"), script("pause"))?;
        assert_eq!(pair.boundary, 457);
        assert_eq!(pair.left.at, 466);
        assert_eq!(pair.right.report["anchor"]["branch"], Value::Null);
        assert_eq!(pair.inputs["after"]["until_exclusive"], 457);
        assert_eq!(
            pair.inputs["unpaired"][0],
            pair.left.take.local().tick - 457
        );
        assert_eq!(pair.inputs["unpaired"][1], 0);
        let fire = pair
            .milestones
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["event"] == "fire")
            .unwrap();
        assert_eq!(fire["right"], Value::Null);
        assert_eq!(fire["delta"], Value::Null);
        Ok(())
    }

    #[test]
    fn compare_a_fixed_boundary_even_if_the_two_outcomes_move_the_event() -> Result<()> {
        let take = Take::load(&Source::Sample)?;
        let a = Variant::new(&take, include_bytes!("../../examples/commit.json").to_vec())?;
        let mut b = Variant::new(&take, include_bytes!("../../examples/evade.json").to_vec())?;
        let diff = a.compare(&b)?;
        assert_eq!(a.at, 1020);
        assert_eq!(diff["different_by_seat"], json!([0, 0, 0, 1]));
        assert_eq!(diff["first"]["input"], 954);
        assert_eq!(diff["first"]["left"]["button"], "heavy");
        assert_eq!(diff["first"]["right"]["button"], "light");
        assert_ne!(a.plan, b.plan);
        assert_ne!(a.data, b.data);
        b.seat = 2;
        assert!(a.compare(&b).is_err());
        b.seat = 3;
        b.turns += 1;
        assert!(a.compare(&b).is_err());
        Ok(())
    }
}
