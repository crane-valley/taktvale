//! Portable traces and single-writer, validated checkpoints for a bounded recording.
use super::*;
pub mod take;
use crate::publication::Files;
use serde_json::{Value, json};
use std::path::Path;

const SLOT: &str = "crossing.json";
const MAX_SAVE: u64 = 8192;
pub const MAX_TRANSFER: usize = MAX_BYTES + MAX_SAVE as usize + 4096;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Turn {
    pub frame: Frame,
    pub digest: [u8; 32],
}

#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Save {
    version: u16,
    plan: [u8; 32],
    state: State,
    digest: [u8; 32],
}

pub struct Record<'a> {
    game: Game<'a>,
    digest: [u8; 32],
}

impl<'a> Record<'a> {
    pub fn new(mission: &'a Mission) -> io::Result<Self> {
        let game = Game::new(mission)?;
        let mut hash = Sha256::new();
        hash.update(b"Taktvale crossing v1\0");
        hash.update(mission.id);
        hash.update(serde_json::to_vec(&game.state())?);
        Ok(Self {
            game,
            digest: hash.finalize().into(),
        })
    }

    pub fn tick(&self) -> u32 {
        self.game.tick
    }
    pub fn state(&self) -> State {
        self.game.state()
    }
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
    pub fn summary(&self) -> Value {
        let state = self.state();
        let complete = self.tick() == self.game.mission.ticks();
        let success = state.goals_met();
        json!({"version":VERSION,"plan_sha256":hex(&self.game.mission.id),"trace_sha256":hex(&self.digest),
           "state":state,"solids":self.game.space.solids(),"complete":complete,"success":complete&&success})
    }
    pub fn transfer(&self) -> Value {
        json!({"crossing":self.game.mission.plan,"checkpoint":self.save()})
    }
    fn save(&self) -> Save {
        Save {
            version: VERSION,
            plan: self.game.mission.id,
            state: self.state(),
            digest: self.digest,
        }
    }

    fn commit(&mut self, commands: [Action; 4]) -> io::Result<Turn> {
        self.commit_with(commands, None)
    }

    fn commit_with(
        &mut self,
        commands: [Action; 4],
        schedule: Option<navigation::jobs::Schedule<'_>>,
    ) -> io::Result<Turn> {
        let frame = self.game.step_with(commands, schedule)?;
        let mut hash = Sha256::new();
        hash.update(self.digest);
        hash.update(serde_json::to_vec(&frame)?);
        self.digest = hash.finalize().into();
        Ok(Turn {
            frame,
            digest: self.digest,
        })
    }

    fn inputs(&self) -> io::Result<[Action; 4]> {
        self.game
            .mission
            .turns
            .get(self.tick() as usize)
            .copied()
            .ok_or_else(|| invalid("Crossing has ended"))
    }

    pub fn advance(&mut self) -> io::Result<Turn> {
        self.commit(self.inputs()?)
    }
    pub fn advance_to(&mut self, stop: u32) -> io::Result<()> {
        if !(self.tick()..=self.game.mission.ticks()).contains(&stop) {
            return Err(invalid("Invalid crossing stop tick"));
        }
        while self.tick() < stop {
            self.advance()?;
        }
        Ok(())
    }
    fn restore(mission: &'a Mission, store: &Files) -> io::Result<Self> {
        let bytes = store.read(SLOT, MAX_SAVE)?;
        let save: Save = serde_json::from_slice(&bytes)?;
        if serde_json::to_vec(&save)? != bytes {
            return Err(invalid("Noncanonical crossing save"));
        }
        Self::verify(mission, save)
    }

    fn verify(mission: &'a Mission, save: Save) -> io::Result<Self> {
        if save.version != VERSION || save.plan != mission.id || save.state.tick > mission.ticks() {
            return Err(invalid("Crossing plan, version or tick mismatch"));
        }
        let mut result = Self::new(mission)?;
        result.advance_to(save.state.tick)?;
        result.restore_search(&save)?;
        Ok(result)
    }

    fn restore_search(&mut self, save: &Save) -> io::Result<()> {
        if self.save() != *save {
            return Err(invalid("Checkpoint and replay disagree"));
        }
        if let Some(query) = save.state.pending {
            self.game.route.search = self
                .game
                .nav
                .restore(query)
                .map_err(|_| invalid("Stale saved route"))?;
        }
        Ok(())
    }

    /// Send the remaining recorded commands through four bound seats. Only
    /// decoded inputs may drive this instance. An independent replay is the oracle.
    pub fn lab(&mut self, player_host: bool) -> io::Result<transport::Traffic> {
        let mission = self.game.mission;
        let start = self.tick();
        if start == mission.ticks() {
            return Err(invalid("Crossing lab needs a remaining turn"));
        }
        let mut baseline = Self::new(mission)?;
        baseline.advance_to(start)?;
        if baseline.save() != self.save() {
            return Err(invalid("Crossing lab prefix mismatch"));
        }
        let mut turns = Vec::new();
        while baseline.tick() < mission.ticks() {
            let commands = baseline.inputs()?.map(|a| a as u8);
            turns.push((commands, baseline.advance()?.digest));
        }
        let traffic = transport::verify(player_host, start, mission.id, &turns, |tick, bytes| {
            if tick != self.tick() {
                return Err(invalid("Unexpected crossing submission tick"));
            }
            let [a, b, c, d] = bytes.map(Action::decode);
            let inputs = [a?, b?, c?, d?];
            if inputs != self.inputs()? {
                return Err(invalid("Unexpected crossing submission"));
            }
            Ok(self.commit(inputs)?.digest)
        })?;
        if baseline.save() != self.save() {
            return Err(invalid("Crossing lab replay mismatch"));
        }
        Ok(traffic)
    }
}

/// Resume a self-contained checkpoint without opening a world directory.
pub fn resume(bytes: &[u8]) -> io::Result<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Transfer {
        crossing: plan::Plan,
        checkpoint: Save,
    }
    if bytes.len() > MAX_TRANSFER {
        return Err(invalid("Crossing transfer too large"));
    }
    let Transfer {
        crossing,
        checkpoint,
    } = serde_json::from_slice(bytes)?;
    let mut raw: Value = serde_json::from_slice(bytes)?;
    let map = raw
        .as_object_mut()
        .ok_or_else(|| invalid("Expected a crossing transfer object"))?;
    if map.get("checkpoint") != Some(&serde_json::to_value(&checkpoint)?) {
        return Err(invalid("Invalid crossing transfer"));
    }
    let mission = Mission::validate(
        crossing,
        map.remove("crossing")
            .ok_or_else(|| invalid("Missing crossing"))?,
    )?;
    let mut r = Record::verify(&mission, checkpoint)?;
    r.advance_to(mission.ticks())?;
    Ok(r.summary())
}

fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        write!(&mut s, "{b:02x}").unwrap();
        s
    })
}

pub struct Store;

impl Store {
    pub fn open<'a>(mission: &'a Mission, root: &Path) -> io::Result<Record<'a>> {
        let files = Files::acquire(root, false)?;
        Record::restore(mission, &files)
    }

    pub fn save<'a>(
        mission: &'a Mission,
        root: &Path,
        stop: u32,
        new: bool,
    ) -> io::Result<Record<'a>> {
        if stop > mission.ticks() {
            return Err(invalid("Invalid crossing stop tick"));
        }
        let files = Files::acquire(root, new)?;
        let mut record = if new {
            Record::new(mission)?
        } else {
            Record::restore(mission, &files)?
        };
        if !new && stop <= record.tick() {
            return Err(invalid("Advance beyond the committed crossing tick"));
        }
        record.advance_to(stop)?;
        let bytes = serde_json::to_vec(&record.save())?;
        if bytes.len() as u64 > MAX_SAVE {
            return Err(invalid("Oversized crossing checkpoint"));
        }
        files.publish(SLOT, &bytes)?;
        if files.read(SLOT, MAX_SAVE)? != bytes {
            return Err(invalid("Published checkpoint changed"));
        }
        Ok(record)
    }
}

fn mismatch(a: &Value, b: &Value, path: &mut String) -> Option<(Value, Value)> {
    if a == b {
        return None;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys = x
                .keys()
                .chain(y.keys())
                .collect::<std::collections::BTreeSet<_>>();
            for k in keys {
                if x.get(k) != y.get(k) {
                    path.push('/');
                    path.push_str(k);
                    if !x.contains_key(k) || !y.contains_key(k) {
                        return Some((a[k].clone(), b[k].clone()));
                    }
                    return mismatch(&a[k], &b[k], path);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                if x.get(i) != y.get(i) {
                    path.push_str(&format!("/{i}"));
                    if i >= x.len().min(y.len()) {
                        return Some((a[i].clone(), b[i].clone()));
                    }
                    return mismatch(&a[i], &b[i], path);
                }
            }
        }
        _ => {}
    }
    Some((a.clone(), b.clone()))
}

fn difference(tick: u32, phase: &str, left: Value, right: Value) -> Value {
    let mut field = String::new();
    let (before, after) = mismatch(&left, &right, &mut field).expect("unequal crossing reports");
    json!({"tick":tick,"phase":phase,"field":field,"before":before,"after":after})
}

fn frame_difference(x: &Frame, y: &Frame) -> io::Result<Option<Value>> {
    if x == y {
        return Ok(None);
    }
    // Report command IDs before any downstream differences in the state.
    let mut delta = if x.commands != y.commands {
        difference(
            x.tick,
            "commands",
            serde_json::to_value(&x.commands)?,
            serde_json::to_value(&y.commands)?,
        )
    } else if x.ai != y.ai {
        difference(
            x.tick,
            "ai",
            serde_json::to_value(&x.ai)?,
            serde_json::to_value(&y.ai)?,
        )
    } else {
        difference(
            x.tick,
            "after",
            serde_json::to_value(&x.after)?,
            serde_json::to_value(&y.after)?,
        )
    };
    delta["left_seats"] = json!(x.commands.iter().map(|c| c.seat).collect::<Vec<_>>());
    delta["right_seats"] = json!(y.commands.iter().map(|c| c.seat).collect::<Vec<_>>());

    Ok(Some(delta))
}

/// Compare the simulated effects of two recordings. Identity still changes
/// when the authored inputs differ without affecting an observable turn.
pub fn compare(a: &Mission, b: &Mission) -> io::Result<Value> {
    let mut left = Record::new(a)?;
    let mut right = Record::new(b)?;
    let mut diff = None;
    if left.state() != right.state() {
        diff = Some(difference(
            0,
            "initial",
            serde_json::to_value(left.state())?,
            serde_json::to_value(right.state())?,
        ));
    }
    while diff.is_none() && left.tick() < a.ticks().min(b.ticks()) {
        let x = left.advance()?.frame;
        let y = right.advance()?.frame;
        diff = frame_difference(&x, &y)?;
    }
    if diff.is_none() && a.ticks() != b.ticks() {
        diff = Some(
            json!({"tick":left.tick(),"phase":"length","field":"/ticks","before":a.ticks(),"after":b.ticks()}),
        );
    }
    Ok(
        json!({"version":VERSION,"same_plan":a.id==b.id,"same_replay":diff.is_none(),"first_difference":diff}),
    )
}
