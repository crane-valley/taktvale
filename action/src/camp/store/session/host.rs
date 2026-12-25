use super::{
    wire::{Header, RequestFrame},
    *,
};
use std::collections::VecDeque;

pub(super) struct Authority {
    store: Store,
    clock: Clock,
    players: u8,
    recent: VecDeque<(Position, Input)>,
    recording: Option<Plan>,
}

const RECEIPTS: usize = 4;
impl Authority {
    pub fn new(store: Store, clock: Clock) -> io::Result<Self> {
        store.check()?;
        if clock == Clock::Race
            && store.camp().map()
                != &Plan::read(crate::camp::SAMPLE.as_bytes())
                    .map_err(invalid)?
                    .map
        {
            return Err(invalid("The race requires the Alder Reach map"));
        }
        Ok(Self {
            players: 0,
            store,
            clock,
            recent: VecDeque::with_capacity(RECENT),
            recording: None,
        })
    }
    pub fn store(&self) -> &Store {
        &self.store
    }
    pub fn participants(&mut self, players: u8) {
        if self.clock == Clock::Race {
            self.players = players;
        }
    }
    fn race(&self) -> Race {
        Race::standings(self.store.camp(), self.players)
    }
    pub fn ticking(&self) -> bool {
        self.clock == Clock::Live || (self.clock == Clock::Race && self.race().running())
    }
    pub fn start(&mut self) -> io::Result<()> {
        if self.clock != Clock::Guided {
            self.deliver()?;
        }
        Ok(())
    }
    pub fn record(&mut self, mut plan: Plan) -> io::Result<()> {
        let end = usize::try_from(self.store.cursor())
            .map_err(|_| invalid("Plan cursor exceeds recording limit"))?;
        // At the current cursor run_plan only checks the recorded prefix.
        self.store.run_plan(&plan, end)?;
        plan.inputs.truncate(end);
        self.recording = Some(plan);
        Ok(())
    }
    pub fn export_recording(&self, path: &std::path::Path) -> io::Result<()> {
        self.store.check()?;
        let tape = self
            .recording
            .as_ref()
            .ok_or_else(|| invalid("No recording in this session"))?;
        if tape.inputs.len() as u64 != self.store.cursor() {
            return Err(invalid(
                "Session exceeded recording limit. World remains saved",
            ));
        }
        let bytes = codec::json(tape)?;
        let plan = Plan::read(&bytes).map_err(invalid)?;
        let check = Replica::play(plan)?;
        if check.position != self.position() || !check.matches_image(&self.store.image)? {
            return Err(invalid("Recording differs from committed settlement"));
        }
        crate::publication::export(&self.store.files, path, &bytes)
    }
    fn position(&self) -> Position {
        Position {
            revision: self.store.at,
            tip: self.store.tip,
        }
    }
    fn step(&mut self, input: Input) -> io::Result<()> {
        let before = self.position();
        self.store.step(&self.store.tip(), input)?;
        if self.recent.len() == RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back((before, input));
        if let Some(tape) = &mut self.recording
            && tape.inputs.len() < crate::camp::MAX_ACTIONS
        {
            tape.inputs.push(input);
        }
        Ok(())
    }
    fn deliver(&mut self) -> io::Result<()> {
        for _ in 0..RECEIPTS {
            let Some(receipt) = self
                .store
                .camp()
                .progress()
                .iter()
                .find_map(|s| s.next_notification)
            else {
                break;
            };
            self.step(Input::Ack(receipt.request.id))?;
        }
        Ok(())
    }
    pub fn advance(&mut self) -> io::Result<()> {
        if self.ticking() {
            self.step(Input::Advance(60))?;
            self.deliver()?;
        }
        Ok(())
    }
    // One entry per published input. An acknowledgement can also publish a
    // delivery, so a cursor cannot substitute for an exact revision and tip.
    fn after(&self, pos: Position) -> Option<usize> {
        if self.position() == pos {
            return Some(0);
        }
        self.recent
            .iter()
            .rev()
            .position(|(prev, _)| *prev == pos)
            .map(|n| n + 1)
    }
    fn admit(&self, role: Role, from: Position, input: Input) -> Outcome {
        match (self.clock, role, input) {
            (_, Role::Builder(id), Input::Issue(r)) if r.id.0 == id => {}
            (Clock::Guided, Role::Builder(id), Input::Ack(k)) if k.0 == id => {}
            (
                Clock::Guided,
                Role::Director,
                Input::Advance(_) | Input::Set { .. } | Input::Renew { .. },
            ) => {}
            (
                Clock::Live,
                Role::Builder(_),
                Input::Set {
                    mode: Mode::Active, ..
                },
            ) => {}
            _ => return Outcome::Forbidden,
        }
        if self.clock != Clock::Guided
            && let Input::Issue(r) = input
        {
            let camp = self.store.camp();
            if let Some(old) = camp.lookup(r.id).map(|s| s.request).or_else(|| {
                camp.pending(r.id.0)?
                    .iter()
                    .copied()
                    .find(|prior| prior.id == r.id)
            }) {
                return if old == r {
                    Outcome::Duplicate
                } else {
                    Outcome::Conflict
                };
            }
            if self.clock == Clock::Race && !self.race().allows(camp, r) {
                return Outcome::Forbidden;
            }
            // Independent seats can act on the same view. Require an exact
            // retained prefix and enough room for the action and receipts.
            if !self.after(from).is_some_and(|n| n < RECENT - RECEIPTS) {
                return Outcome::Stale;
            }
            if camp.next(r.id.0, r.task) != Some(r) {
                return Outcome::OutOfOrder;
            }
        } else if self.position() != from {
            return Outcome::Stale;
        }
        Outcome::Applied
    }
    pub fn respond(&mut self, request: RequestFrame, output: &mut Vec<u8>) -> io::Result<()> {
        self.store.check()?;
        let outcome = match (request.from, request.input) {
            (Some(pos), Some(input)) => {
                let admitted = self.admit(request.role, pos, input);
                if admitted == Outcome::Applied {
                    self.step(input)?;
                    if self.clock != Clock::Guided {
                        self.deliver()?;
                    }
                }
                admitted
            }
            (_, None) => Outcome::Synced,
            _ => return Err(invalid("Missing settlement base")),
        };
        self.send(request.from, outcome, output)
    }
    fn send(
        &self,
        from: Option<Position>,
        outcome: Outcome,
        output: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut header = Header {
            clock: self.clock,
            players: self.players,
            position: self.position(),
            outcome,
            delivery: Delivery::Current,
            bytes: 0,
        };
        match from.and_then(|pos| self.after(pos)) {
            Some(0) => header.write(output),
            Some(n) => {
                header.delivery = Delivery::Inputs;
                header.bytes = wire::INPUT * n;
                header.write(output);
                for &(_, input) in self.recent.iter().skip(self.recent.len() - n) {
                    wire::push(output, input);
                }
            }
            None => {
                let bytes = codec::encode(
                    Kind::Transfer,
                    self.store.at,
                    self.store.tip,
                    &self.store.image,
                )?;
                header.delivery = Delivery::Snapshot;
                header.bytes = bytes.len();
                header.write(output);
                output.extend_from_slice(&bytes);
            }
        }
        Ok(())
    }
    pub fn refuse(&self, outcome: Outcome, output: &mut Vec<u8>) {
        Header {
            clock: self.clock,
            players: self.players,
            position: self.position(),
            outcome,
            delivery: Delivery::Current,
            bytes: 0,
        }
        .write(output);
    }
}
