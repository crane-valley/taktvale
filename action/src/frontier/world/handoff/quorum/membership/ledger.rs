use super::super::MAX_SLOTS;
use super::{
    Acceptance, Change, Config, Decision, Edit, Item, Promise, Result, State, Ticket, WorldJournal,
    WorldSave, checksum, invalid,
};
use crate::publication::Files;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

const FILE: &str = "voter.json";
const LIMIT: usize = 4 << 20;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cursor {
    pub slots: usize,
    pub head: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u8,
    id: u8,
    anchor: String,
    ports: [u16; 3],
    seed: WorldSave,
    log: Vec<Decision>,
    round: Promise,
}

impl Record {
    fn cluster(&self) -> String {
        checksum(
            b"taktvale-pool-cluster-v1\0",
            (&self.anchor, self.ports, self.seed.digest()),
        )
    }

    fn digest(&self) -> String {
        checksum(b"taktvale-pool-ledger-v1\0", self)
    }

    fn publish(&self, files: &Files) -> Result<()> {
        let bytes = serde_json::to_vec(&(self, self.digest()))?;
        if bytes.len() > LIMIT {
            return Err(invalid("record_limit"));
        }
        files.publish(FILE, &bytes)
    }
}

pub(super) fn initialize(
    dir: &Path,
    id: u8,
    anchor: &str,
    ports: [u16; 3],
    seed: &WorldSave,
) -> Result<String> {
    let record = Record {
        version: 1,
        id,
        anchor: anchor.into(),
        ports,
        seed: seed.clone(),
        log: vec![],
        round: Promise::default(),
    };
    record.publish(&Files::acquire(dir, true)?)?;
    Ok(record.cluster())
}

pub(super) struct Ledger {
    files: Files,
    record: Record,
    failed: bool,
    pub cluster: String,
    pub state: State,
    port: u16,
    ready: Option<WorldJournal>,
    trial: Option<(Item, State, WorldJournal)>,
}

impl Ledger {
    pub fn open(dir: &Path, id: u8, port: u16, count: u8, anchor: &str) -> Result<Self> {
        let files = Files::acquire(dir, false)?;
        let data = files.read(FILE, LIMIT as u64)?;
        let (record, digest): (Record, String) =
            serde_json::from_slice(&data).map_err(|_| invalid("invalid_pool_record"))?;
        if record.version != 1
            || record.id != id
            || !(1..=count).contains(&id)
            || record.anchor != anchor
            || record.log.len() > MAX_SLOTS
            || record.digest() != digest
            || serde_json::to_vec(&(&record, digest))? != data
        {
            return Err(invalid("invalid_pool_record"));
        }
        let cluster = record.cluster();
        let config = Config::initial(count, record.ports)?;
        let (mut state, mut world) = State::seed(&cluster, &record.seed, config)?;
        for decision in &record.log {
            if state.config.retired.contains(&id) {
                return Err(invalid("retired_server"));
            }
            state.config.validate(decision)?;
            state.apply(&mut world, &decision.vote.entry)?;
            Self::check_route(&state.config, id, port)?;
        }
        Self::check_route(&state.config, id, port)?;
        let mut ledger = Self {
            files,
            record,
            failed: false,
            cluster,
            state,
            port,
            ready: Some(world),
            trial: None,
        };
        if let Some(b) = ledger.record.round.promised {
            ledger.check_slot(&ledger.state.game.head, b)?;
        }
        if let Some(vote) = ledger.record.round.accepted.clone() {
            if Some(vote.ballot) > ledger.record.round.promised {
                return Err(invalid("invalid_acceptance"));
            }
            ledger.check_slot(vote.entry.parent(), vote.ballot)?;
            ledger.review(&vote.entry)?;
        }
        Ok(ledger)
    }

    fn check_route(config: &Config, id: u8, port: u16) -> Result<()> {
        if port == 0 || config.site(id).is_some_and(|site| site.port != port) {
            return Err(invalid("wrong_server_port"));
        }
        Ok(())
    }

    pub fn healthy(&self) -> Result<()> {
        if self.failed {
            Err(invalid("restart_voter"))
        } else {
            Ok(())
        }
    }

    fn save(&mut self) -> Result<()> {
        // Publication errors can happen after the new image became visible.
        self.failed = true;
        self.record.publish(&self.files)?;
        self.failed = false;
        Ok(())
    }

    pub fn status(&self) -> Value {
        let id = self.record.id;
        let config = &self.state.config;
        let game = &self.state.game;
        let role = if config.site(id).is_some() {
            "voter"
        } else if config.retired.contains(&id) {
            "retired"
        } else {
            "learner"
        };
        json!({
            "cluster":self.cluster, "member":id, "role":role, "port":self.port,
            "voters":config.active, "retired":config.retired, "epoch":config.epoch,
            "head":game.head, "slots":self.record.log.len(), "owner":game.owner,
            "world":game.tape.summary(), "boundary":game.tape.expedition().tick,
            "writer":game.writer, "promised":self.record.round.promised,
            "accepted":self.record.round.accepted.is_some()
        })
    }

    pub fn cursor(&self) -> Cursor {
        Cursor {
            slots: self.record.log.len(),
            head: self.state.game.head.clone(),
        }
    }

    fn check_slot(&self, parent: &str, ballot: Ticket) -> Result<()> {
        self.healthy()?;
        self.state.config.voter(self.record.id)?;
        self.state.config.ballot(ballot)?;
        if self.state.game.head != parent {
            return Err(invalid("stale_head"));
        }
        if self.record.log.len() == MAX_SLOTS {
            return Err(invalid("slot_limit"));
        }
        Ok(())
    }

    pub fn promised(&self) -> Option<Ticket> {
        self.record.round.promised
    }

    pub fn next(&self, floor: Option<Ticket>) -> Result<Ticket> {
        let mut round = self.record.round.clone();
        round.promised = round.promised.max(floor);
        round.next(self.record.id)
    }

    pub fn prepare(&mut self, parent: &str, ballot: Ticket) -> Result<Promise> {
        self.check_slot(parent, ballot)?;
        if !self.record.round.promise(ballot)? {
            return Err(invalid("preempted"));
        }
        self.save()?;
        Ok(self.record.round.clone())
    }

    fn world(&mut self) -> Result<WorldJournal> {
        self.trial = None;
        match self.ready.take() {
            Some(world) => Ok(world),
            None => self.state.game.tape.verify().map_err(invalid),
        }
    }

    pub fn play(&mut self, change: Change, to: u8) -> Result<Item> {
        self.state.config.voter(to)?;
        let mut world = self.world()?;
        let (entry, game) = self
            .state
            .game
            .run(&mut world, self.record.id, change, to)?;
        let next = State {
            game,
            config: self.state.config.clone(),
        };
        let item = Item::Play(entry);
        self.trial = Some((item.clone(), next, world));
        Ok(item)
    }

    pub fn edit(&mut self, edit: Edit) -> Result<Item> {
        let item = Item::Configure {
            parent: self.state.game.head.clone(),
            actor: self.record.id,
            edit,
        };
        self.review(&item)?;
        Ok(item)
    }

    fn review(&mut self, item: &Item) -> Result<()> {
        if self.trial.as_ref().is_some_and(|t| t.0 == *item) {
            return Ok(());
        }
        let mut world = self.world()?;
        let mut next = self.state.clone();
        next.apply(&mut world, item)?;
        self.trial = Some((item.clone(), next, world));
        Ok(())
    }

    pub fn accept(&mut self, vote: Acceptance) -> Result<()> {
        self.check_slot(vote.entry.parent(), vote.ballot)?;
        if self.record.round.needs_vote(&vote)? {
            self.review(&vote.entry)?;
            self.record.round.accepted = Some(vote);
            self.save()?;
        }
        Ok(())
    }

    pub fn suffix(&self, base: &Cursor, through: &Cursor) -> Result<&[Decision]> {
        let at = |cursor: &Cursor| {
            if cursor.slots == 0 {
                cursor.head == self.cluster
            } else {
                self.record
                    .log
                    .get(cursor.slots - 1)
                    .is_some_and(|d| cursor.head == d.vote.entry.head())
            }
        };
        if !at(base) || !at(through) || base.slots > through.slots {
            return Err(invalid("divergent_prefix"));
        }
        Ok(&self.record.log[base.slots..through.slots])
    }

    pub fn fetch(&self, id: u8, base: &Cursor) -> Result<Vec<Decision>> {
        self.state.config.voter(self.record.id)?;
        let suffix = self.suffix(base, &self.cursor())?;
        if self.state.config.site(id).is_some() {
            return Ok(suffix.to_vec());
        }
        let end = suffix.iter().position(|d| matches!(
            d.vote.entry, Item::Configure { edit: Edit::Remove(removed), .. } if removed == id
        )).ok_or_else(|| invalid("not_voter"))?;
        Ok(suffix[..=end].to_vec())
    }

    // Validate the complete suffix against successively replayed electorates.
    // A bad last decision cannot activate a new member or erase a promise.
    pub fn learn(&mut self, base: &Cursor, entries: Vec<Decision>) -> Result<Cursor> {
        self.healthy()?;
        if &self.cursor() != base || entries.len() > MAX_SLOTS - base.slots {
            return Err(invalid("invalid_suffix"));
        }
        let Some(first) = entries.first() else {
            return Ok(self.cursor());
        };
        if let Some(prior) = &self.record.round.accepted
            && prior.ballot >= first.vote.ballot
            && prior.entry != first.vote.entry
        {
            return Err(invalid("conflicting_votes"));
        }
        self.state.config.validate(first)?;
        self.review(&first.vote.entry)?;
        let (_, mut state, mut world) = self.trial.take().ok_or_else(|| invalid("no_trial"))?;
        let id = self.record.id;
        if self.state.config.retired.contains(&id) {
            return Err(invalid("retired_server"));
        }
        Self::check_route(&state.config, id, self.port)?;
        for decision in &entries[1..] {
            if state.config.retired.contains(&id) {
                return Err(invalid("retired_server"));
            }
            state.config.validate(decision)?;
            state.apply(&mut world, &decision.vote.entry)?;
            Self::check_route(&state.config, id, self.port)?;
        }
        self.record.log.extend(entries);
        self.record.round = Promise::default();
        self.save()?;
        self.state = state;
        self.ready = Some(world);
        Ok(self.cursor())
    }
}
