//! Accepted inputs and verified pauses for a four-seat crossing.
use super::*;

pub const MAX_TAKE_BYTES: usize = 384 << 10;
pub const MAX_EXTENSION: usize = 128;
pub const MAX_EDIT_BYTES: usize = MAX_TAKE_BYTES + MAX_BYTES + 4096;
const FORMAT: u16 = 1;
pub type Overrides = [Option<Action>; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Offline,
    Player,
    Dedicated,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CrossingView {
    pub state: State,
    pub solids: Vec<Solid>,
    pub tree: Solid,
    pub log: Solid,
    pub shelter: Solid,
    pub goal: Point,
    pub price: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub survival: Option<Survival>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hauling: Option<Hauling>,
}

pub struct Live<'a> {
    record: Record<'a>,
    inputs: Vec<[Action; 4]>,
    link: Option<transport::Loopback>,
    active: bool,
}

pub struct Take {
    mission: Mission,
    inputs: Vec<[Action; 4]>,
    checkpoint: Save,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::crossing) struct Document {
    version: u16,
    crossing: plan::Plan,
    inputs: Vec<[Action; 4]>,
    checkpoint: Save,
}

fn input_hash(inputs: &[[Action; 4]]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"Taktvale crossing inputs v1\0");
    h.update((inputs.len() as u32).to_le_bytes());
    for row in inputs {
        h.update(row.map(|action| action as u8));
    }
    h.finalize().into()
}

impl<'a> Live<'a> {
    pub fn new(mission: &'a Mission) -> io::Result<Self> {
        Ok(Self {
            record: Record::new(mission)?,
            inputs: Vec::with_capacity(mission.ticks() as usize),
            link: None,
            active: true,
        })
    }

    fn ready(&self) -> io::Result<()> {
        if !self.active {
            return Err(invalid(
                "Resume a verified take after an interrupted command",
            ));
        }
        Ok(())
    }

    pub fn connect(&mut self, host: Host) -> io::Result<()> {
        self.ready()?;
        if self.link.is_some() {
            return Err(invalid("Crossing already connected"));
        }
        if host != Host::Offline {
            let start = self.tick();
            let mission = self.record.game.mission;
            self.link = Some(transport::Loopback::open(
                host == Host::Player,
                start,
                mission.ticks() - start,
                mission.identity(),
            )?);
        }
        Ok(())
    }

    pub(in crate::crossing) fn lobby_scope(&self) -> io::Result<([u8; 32], [u8; 32])> {
        self.ready()?;
        if self.link.is_some() || self.tick() >= self.end() {
            return Err(invalid(
                "A crossing lobby needs an offline prefix with turns remaining",
            ));
        }
        Ok((self.record.game.mission.identity(), self.record.digest()))
    }

    pub(in crate::crossing) fn party_turn(
        &mut self,
        actions: [Action; 4],
        expected: Option<[u8; 32]>,
    ) -> io::Result<[u8; 32]> {
        // Do not expose a partial or divergent turn as a restart point.
        // Rebuild the verified prefix only on this terminal path.
        let count = self.inputs.len();
        let failure = match self.step(actions) {
            Ok(turn) if expected.is_none_or(|digest| digest == turn.digest) => {
                return Ok(turn.digest);
            }
            Ok(_) => invalid("Crossing guest disagrees with the host trace"),
            Err(e) => e,
        };
        self.active = false;
        let mut restored = Self::new(self.record.game.mission)?;
        for &accepted in &self.inputs[..count] {
            restored.step(accepted)?;
        }
        *self = restored;
        Err(failure)
    }

    pub fn traffic(&self) -> Option<transport::Traffic> {
        self.link.as_ref().map(transport::Loopback::traffic)
    }

    pub fn tick(&self) -> u32 {
        self.record.tick()
    }
    pub fn end(&self) -> u32 {
        self.record.game.mission.ticks()
    }
    pub fn guided(&self) -> io::Result<[Action; 4]> {
        self.ready()?;
        self.record.inputs()
    }

    pub fn view(&self) -> io::Result<CrossingView> {
        self.ready()?;
        let game = &self.record.game;
        let plan = &game.mission.plan;
        Ok(CrossingView {
            state: game.state(),
            solids: game.space.solids().to_vec(),
            tree: plan.tree,
            log: plan.log,
            shelter: plan.shelter,
            goal: plan.goal,
            price: plan.cost,
            survival: plan.survival,
            hauling: plan.hauling,
        })
    }

    pub fn control(&mut self, overrides: Overrides) -> io::Result<Turn> {
        let guide = self.guided()?;
        self.step(std::array::from_fn(|i| overrides[i].unwrap_or(guide[i])))
    }

    pub fn step(&mut self, actions: [Action; 4]) -> io::Result<Turn> {
        self.step_with(actions, None)
    }

    pub(in crate::crossing) fn step_with(
        &mut self,
        actions: [Action; 4],
        schedule: Option<navigation::jobs::Schedule<'_>>,
    ) -> io::Result<Turn> {
        self.ready()?;
        if self.tick() >= self.end() {
            return Err(invalid("Crossing has ended"));
        }
        self.record.game.mission.validate_inputs(actions)?;
        // A host may commit before a guest loses the reply. Do not let
        // callers export or continue that partially delivered turn.
        self.active = false;
        let tick = self.record.tick();
        let (accepted, turn) = if let Some(link) = &mut self.link {
            let mut applied = None;
            link.step(tick, actions.map(|a| a as u8), |t, bytes| {
                if t != tick {
                    return Err(invalid("Crossing host tick changed"));
                }
                let [a, b, c, d] = bytes.map(Action::decode);
                let commands = [a?, b?, c?, d?];
                let turn = self.record.commit_with(commands, schedule)?;
                let digest = turn.digest;
                applied = Some((commands, turn));
                Ok(digest)
            })?;
            applied.ok_or_else(|| invalid("Missing crossing turn"))?
        } else {
            (actions, self.record.commit_with(actions, schedule)?)
        };
        self.inputs.push(accepted);
        self.active = true;
        Ok(turn)
    }

    pub fn guide_to(&mut self, stop: u32) -> io::Result<()> {
        self.ready()?;
        if !(self.tick()..=self.end()).contains(&stop) {
            return Err(invalid("Invalid crossing stop tick"));
        }
        while self.tick() < stop {
            self.step(self.guided()?)?;
        }
        Ok(())
    }

    pub fn summary(&self) -> io::Result<Value> {
        self.ready()?;
        let mut report = self.record.summary();
        report["input_sha256"] = json!(hex(&input_hash(&self.inputs)));
        Ok(report)
    }

    pub fn capture(&self) -> io::Result<Value> {
        self.ready()?;
        let take = json!({"version":FORMAT,"crossing":self.record.game.mission.plan,"inputs":self.inputs,"checkpoint":self.record.save()});
        if serde_json::to_vec(&take)?.len() > MAX_TAKE_BYTES {
            return Err(invalid("Crossing take too large"));
        }
        Ok(take)
    }
}

impl Take {
    pub fn read(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > MAX_TAKE_BYTES {
            return Err(invalid("Crossing take too large"));
        }
        Self::validate(
            serde_json::from_slice(bytes)?,
            serde_json::from_slice(bytes)?,
        )
    }

    pub fn extension(bytes: &[u8]) -> io::Result<(Self, Vec<Overrides>)> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Extension {
            take: Document,
            steps: Vec<Overrides>,
        }
        if bytes.len() > MAX_EDIT_BYTES {
            return Err(invalid("Crossing edit too large"));
        }
        let Extension { take, steps } = serde_json::from_slice(bytes)?;
        let mut raw: Value = serde_json::from_slice(bytes)?;
        let root = raw
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a crossing extension object"))?;
        if !(1..=MAX_EXTENSION).contains(&steps.len())
            || root.get("steps") != Some(&serde_json::to_value(&steps)?)
        {
            return Err(invalid("Invalid extension length"));
        }
        let checked = Self::validate(
            take,
            root.remove("take").ok_or_else(|| invalid("Missing take"))?,
        )?;
        if checked.ticks() + steps.len() as u32 > checked.mission.ticks() {
            return Err(invalid("Extension ends beyond plan"));
        }
        for step in &steps {
            checked
                .mission
                .validate_inputs(step.map(|a| a.unwrap_or_default()))?;
        }
        Ok((checked, steps))
    }

    pub fn edit(bytes: &[u8]) -> io::Result<(Self, Mission)> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Edit {
            take: Document,
            crossing: plan::Plan,
        }
        if bytes.len() > MAX_EDIT_BYTES {
            return Err(invalid("Crossing edit too large"));
        }
        let Edit { take, crossing } = serde_json::from_slice(bytes)?;
        let mut raw: Value = serde_json::from_slice(bytes)?;
        let root = raw
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a crossing retake object"))?;
        let checked = Self::validate(
            take,
            root.remove("take").ok_or_else(|| invalid("Missing take"))?,
        )?;
        let plan = root
            .remove("crossing")
            .ok_or_else(|| invalid("Missing edited crossing"))?;
        if serde_json::to_vec(&plan)?.len() > MAX_BYTES {
            return Err(invalid("Edited crossing plan too large"));
        }
        Ok((checked, Mission::validate(crossing, plan)?))
    }

    pub(in crate::crossing) fn validate(doc: Document, mut raw: Value) -> io::Result<Self> {
        if doc.version != FORMAT
            || doc.inputs.len() > MAX_TICKS as usize
            || doc.inputs.len() != doc.checkpoint.state.tick as usize
        {
            return Err(invalid("Unexpected take version or input count"));
        }
        if serde_json::to_vec(&raw)?.len() > MAX_TAKE_BYTES {
            return Err(invalid("Embedded take too large"));
        }
        let object = raw
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a named take"))?;
        if object.get("checkpoint") != Some(&serde_json::to_value(&doc.checkpoint)?)
            || object.get("inputs") != Some(&serde_json::to_value(&doc.inputs)?)
        {
            return Err(invalid("Invalid crossing checkpoint fields"));
        }
        let crossing = object
            .remove("crossing")
            .ok_or_else(|| invalid("Missing crossing plan"))?;
        if serde_json::to_vec(&crossing)?.len() > MAX_BYTES {
            return Err(invalid("Embedded crossing plan too large"));
        }
        let mission = Mission::validate(doc.crossing, crossing)?;
        if mission.identity() != doc.checkpoint.plan
            || doc.checkpoint.version != VERSION
            || doc.inputs.len() > mission.ticks() as usize
        {
            return Err(invalid("Take plan, version or length mismatch"));
        }
        let take = Self {
            mission,
            inputs: doc.inputs,
            checkpoint: doc.checkpoint,
        };
        take.resume()?;
        Ok(take)
    }

    pub(in crate::crossing) fn into_recording(self) -> (Mission, Vec<[Action; 4]>) {
        (self.mission, self.inputs)
    }

    pub fn mission(&self) -> &Mission {
        &self.mission
    }
    pub fn ticks(&self) -> u32 {
        self.inputs.len() as u32
    }
    pub fn inputs(&self) -> &[[Action; 4]] {
        &self.inputs
    }

    pub fn at(&self, boundary: u32) -> io::Result<Live<'_>> {
        let prefix = self
            .inputs
            .get(..boundary as usize)
            .ok_or_else(|| invalid("Boundary beyond the take"))?;
        let mut live = Live::new(&self.mission)?;
        for &commands in prefix {
            live.step(commands)?;
        }
        if boundary == self.ticks() {
            live.record.restore_search(&self.checkpoint)?;
        }
        Ok(live)
    }

    pub fn resume(&self) -> io::Result<Live<'_>> {
        self.at(self.ticks())
    }

    /// Reuse the original accepted commands even if the edited guide changes.
    pub fn retake<'a>(&self, edited: &'a Mission) -> io::Result<(Live<'a>, Value)> {
        if self.ticks() > edited.ticks() {
            return Err(invalid("New plan ends before the take"));
        }
        let mut left = Record::new(&self.mission)?;
        let mut right = Live::new(edited)?;
        let mut delta = if left.state() != right.record.state() {
            Some(difference(
                0,
                "initial",
                serde_json::to_value(left.state())?,
                serde_json::to_value(right.record.state())?,
            ))
        } else {
            None
        };
        for &actions in &self.inputs {
            let turn = right.step(actions)?;
            if delta.is_none() {
                delta = frame_difference(&left.commit(actions)?.frame, &turn.frame)?;
            }
        }
        let comparison = json!({"version":FORMAT,"same_plan":self.mission.identity()==edited.identity(),
            "same_replay":delta.is_none(),"first_difference":delta,
            "input_sha256":hex(&input_hash(&self.inputs)),"ticks":self.ticks()});
        Ok((right, comparison))
    }

    pub fn check_host(&self, host: Host, boundary: u32) -> io::Result<Value> {
        if boundary >= self.ticks() {
            return Err(invalid("Choose a nonempty take suffix"));
        }
        let mut play = self.at(boundary)?;
        play.connect(host)?;
        let mut oracle = self.at(boundary)?;
        for &actions in &self.inputs[boundary as usize..] {
            if play.step(actions)? != oracle.step(actions)? {
                return Err(invalid("Host replay diverged"));
            }
        }
        play.record.restore_search(&self.checkpoint)?;
        Ok(
            json!({"version":FORMAT,"start":boundary,"traffic":play.traffic(),"replay":play.summary()?}),
        )
    }
}
