use super::{
    Active, Change, Entry, MAX_SLOTS, Member, Result, WorldJournal, WorldSave, checksum, invalid,
};
#[cfg(feature = "region-tls")]
use super::{
    Input,
    roster::{Admission, Grant},
};
use crate::publication::Files;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[cfg(test)]
mod schedules;

const FILE: &str = "voter.json";
const LIMIT: usize = 4 << 20;

#[cfg(any(feature = "region-tls", test))]
pub(super) fn majority(eligible: usize, replies: usize) -> bool {
    replies <= eligible && replies > eligible - replies
}

#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ballot<M = Member> {
    pub(super) number: u64,
    pub member: M,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vote<M = Member, E = Entry> {
    pub ballot: Ballot<M>,
    pub entry: E,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chosen {
    pub vote: Vote,
    pub witness: Member,
}

impl Chosen {
    pub fn report(&self, actor: Member, change: Change, retry: bool) -> Value {
        let entry = &self.vote.entry;
        let applied = entry.actor == actor && entry.change == change;
        let outcome = if !applied {
            "recovered"
        } else if retry {
            "duplicate"
        } else {
            "committed"
        };
        json!({"applied":applied, "outcome":outcome, "chosen":self, "head":entry.head()})
    }

    fn validate(&self) -> Result<()> {
        if self.vote.ballot.member == self.witness || self.vote.ballot.number == 0 {
            return Err(invalid("invalid_majority"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Round<M = Member, E = Entry> {
    pub promised: Option<Ballot<M>>,
    pub accepted: Option<Vote<M, E>>,
}

impl<M, E> Default for Round<M, E> {
    fn default() -> Self {
        Self {
            promised: None,
            accepted: None,
        }
    }
}

impl<M: Copy + Ord, E: Eq> Round<M, E> {
    pub(super) fn next(&self, member: M) -> Result<Ballot<M>> {
        let number = self
            .promised
            .map_or(0, |b| b.number)
            .checked_add(1)
            .ok_or_else(|| invalid("round_limit"))?;
        Ok(Ballot { number, member })
    }

    pub(super) fn promise(&mut self, ballot: Ballot<M>) -> Result<bool> {
        if ballot.number == 0 {
            return Err(invalid("invalid_ballot"));
        }
        if Some(ballot) <= self.promised {
            return Ok(false);
        }
        self.promised = Some(ballot);
        Ok(true)
    }

    pub(super) fn needs_vote(&self, vote: &Vote<M, E>) -> Result<bool> {
        if Some(vote.ballot) != self.promised {
            return Err(invalid("preempted"));
        }
        if let Some(accepted) = &self.accepted
            && accepted.ballot == vote.ballot
        {
            return if accepted == vote {
                Ok(false)
            } else {
                Err(invalid("conflicting_votes"))
            };
        }
        Ok(true)
    }

    pub fn select(self, other: Self) -> Result<Option<E>> {
        Self::highest([self, other])
    }

    pub(super) fn highest(mut reports: impl AsMut<[Self]>) -> Result<Option<E>> {
        let reports = reports.as_mut();
        // At most four reports. A newer ballot must not hide evidence
        // that another ballot carried two different commands.
        for (i, report) in reports.iter().enumerate() {
            if let Some(vote) = &report.accepted
                && reports[..i]
                    .iter()
                    .filter_map(|r| r.accepted.as_ref())
                    .any(|prior| prior.ballot == vote.ballot && prior.entry != vote.entry)
            {
                return Err(invalid("conflicting_votes"));
            }
        }
        Ok(reports
            .iter_mut()
            .filter_map(|report| report.accepted.take())
            .max_by_key(|vote| vote.ballot)
            .map(|vote| vote.entry))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u8,
    group: String,
    member: Member,
    seed: WorldSave,
    log: Vec<Chosen>,
    round: Round,
}

impl Record {
    fn cluster(&self) -> Result<String> {
        if !matches!(self.version, 1..=4)
            || self.group.len() != 32
            || !self
                .group
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid("invalid_group"));
        }
        Ok(checksum(
            b"taktvale-region-cluster-v1\0",
            (&self.group, self.seed.digest()),
        ))
    }

    fn digest(&self) -> String {
        let domain = match self.version {
            4 => b"taktvale-region-voter-v4\0",
            3 => b"taktvale-region-voter-v3\0",
            2 => b"taktvale-region-voter-v2\0",
            _ => b"taktvale-region-voter-v1\0",
        };
        checksum(domain, self)
    }

    fn check_profile(&self, change: &Change) -> Result<()> {
        if matches!(change, Change::Roster(_) | Change::Certificate(_)) && self.version < 3 {
            return Err(invalid("player_profile_required"));
        }
        Ok(())
    }

    fn publish(&self, files: &Files) -> Result<()> {
        let digest = self.digest();
        let bytes = serde_json::to_vec(&(self, digest))?;
        if bytes.len() > LIMIT {
            return Err(invalid("record_limit"));
        }
        files.publish(FILE, &bytes)
    }
}

// Move one verified simulation into a trial. Until the slot is learned,
// exports and fencing still use the unchanged confirmed checkpoint.
// A superseded or rejected trial can always be discarded and replayed.
struct Trial {
    entry: Entry,
    next: Active,
    world: WorldJournal,
}

pub(super) struct Replica {
    ready: Option<WorldJournal>,
    trial: Option<Trial>,
    files: Files,
    record: Record,
    pub cluster: String,
    pub active: Active,
    #[cfg(feature = "region-tls")]
    inputs: [Option<u8>; 4],
    // A failed publication can already have replaced the file. Never reply
    // from an uncertain image, even if the failed write was only a promise.
    failed: bool,
}

impl Replica {
    pub fn bootstrap(dir: &Path, member: Member, group: &str, seed: WorldSave) -> Result<Self> {
        let record = Record {
            version: 1,
            group: group.to_owned(),
            member,
            seed,
            log: vec![],
            round: Round::default(),
        };
        let cluster = record.cluster()?;
        let (active, world) = Active::seed(&cluster, &record.seed)?;
        let files = Files::acquire(dir, true)?;
        record.publish(&files)?;
        Ok(Self {
            ready: Some(world),
            trial: None,
            files,
            record,
            cluster,
            active,
            #[cfg(feature = "region-tls")]
            inputs: [None; 4],
            failed: false,
        })
    }

    pub fn open(dir: &Path, member: Member, group: &str) -> Result<Self> {
        let files = Files::acquire(dir, false)?;
        let data = files.read(FILE, LIMIT as u64)?;
        let (record, digest): (Record, String) =
            serde_json::from_slice(&data).map_err(|_| invalid("invalid_record"))?;
        if record.member != member
            || record.group != group
            || record.log.len() > MAX_SLOTS
            || serde_json::to_vec(&(&record, &digest))? != data
            || record.digest() != digest
        {
            return Err(invalid("invalid_record"));
        }
        let cluster = record.cluster()?;
        let (mut active, mut world) = Active::seed(&cluster, &record.seed)?;
        for choice in &record.log {
            record.check_profile(&choice.vote.entry.change)?;
            choice.validate()?;
            active = active.replay(&mut world, &choice.vote.entry)?;
        }
        let round = &record.round;
        if round.promised.is_some_and(|b| b.number == 0)
            || (record.log.len() == MAX_SLOTS && round != &Round::default())
        {
            return Err(invalid("invalid_promise"));
        }
        let mut result = Self {
            ready: Some(world),
            trial: None,
            files,
            record,
            cluster,
            active,
            #[cfg(feature = "region-tls")]
            inputs: [None; 4],
            failed: false,
        };
        let round = &result.record.round;
        if let Some(vote) = round.accepted.clone() {
            if vote.ballot.number == 0 || Some(vote.ballot) > round.promised {
                return Err(invalid("invalid_acceptance"));
            }
            result.review(&vote.entry)?;
        }
        Ok(result)
    }

    // The first authenticated start upgrades this voter's local record before
    // binding either port. An old binary must also refuse a plaintext restart.
    #[cfg(all(test, feature = "region-tls"))]
    pub fn require_transport(&mut self, secure: bool, players: bool) -> Result<()> {
        self.require_profile(secure, players, false)
    }

    pub fn require_profile(&mut self, secure: bool, players: bool, managed: bool) -> Result<()> {
        if managed && !(secure && players) {
            return Err(invalid("player_profile_required"));
        }
        let version = if managed {
            4
        } else if players {
            3
        } else if secure {
            2
        } else {
            1
        };
        if version < self.record.version {
            return Err(invalid(if self.record.version == 4 {
                "voter_trust_required"
            } else if self.record.version == 3 {
                "player_profile_required"
            } else {
                "region_tls_required"
            }));
        }
        if self.record.version != version {
            self.record.version = version;
            self.save()?;
        }
        Ok(())
    }

    pub fn healthy(&self) -> Result<()> {
        if self.failed {
            return Err(invalid("restart_voter"));
        }
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        self.failed = true;
        self.record.publish(&self.files)?;
        self.failed = false;
        Ok(())
    }

    pub fn status(&self) -> Value {
        json!({
            "cluster":self.cluster, "member":self.record.member, "slots":self.len(),
            "head":self.active.head, "owner":self.active.owner, "writer":self.active.writer,
            "boundary":self.active.tape.expedition().tick, "world":self.active.tape.summary(),
            "promised":self.record.round.promised, "accepted":self.pending()
        })
    }

    pub fn pending(&self) -> bool {
        self.record.round.accepted.is_some()
    }

    pub fn len(&self) -> usize {
        self.record.log.len()
    }

    pub fn suffix(&self, at: usize, head: &str) -> Result<&[Chosen]> {
        if at > self.len() {
            return Err(invalid("behind"));
        }
        let parent = if at == 0 {
            self.cluster.clone()
        } else {
            self.record.log[at - 1].vote.entry.head()
        };
        if parent != head {
            return Err(invalid("different_prefix"));
        }
        Ok(&self.record.log[at..])
    }

    fn history(&self, head: &str) -> Result<&[Chosen]> {
        if self.active.head == head {
            return Ok(&[]);
        }
        let log = &self.record.log;
        let start = log
            .iter()
            .position(|d| d.vote.entry.parent == head)
            .ok_or_else(|| invalid("stale_head"))?;
        Ok(&log[start..])
    }

    // A new grant or certificate is a fence even if a seat is later returned to the same
    // player. A retry may cross physical claims within one roster only.
    #[cfg(feature = "region-tls")]
    pub fn admit(&mut self, player: usize, head: &str, seat: u8, code: u8) -> Result<Admission> {
        let roster = self.active.roster.unwrap_or_default();
        if !matches!(roster.0.get(player), Some(Grant::Player { seat: assigned, .. }) if *assigned == seat)
        {
            return Err(invalid("access_denied"));
        }
        Input::unpack(code).map_err(invalid)?;
        let index = usize::from(seat);
        let history = self.history(head)?;
        if history.iter().any(|d| {
            matches!(
                d.vote.entry.change,
                Change::Roster(_) | Change::Certificate(_)
            )
        }) {
            return Err(invalid("stale_head"));
        }
        if let Some(entry) = history
            .iter()
            .map(|d| &d.vote.entry)
            .find(|e| e.change != Change::Claim)
        {
            return match entry.change {
                Change::Step(codes) if codes[index] == code => {
                    Ok(Admission::Duplicate(entry.head()))
                }
                _ => Err(invalid("stale_head")),
            };
        }
        self.check_slot(&self.active.head)?;
        if self.inputs[index].is_some_and(|old| old != code) {
            return Err(invalid("conflicting_input"));
        }
        self.inputs[index] = Some(code);
        roster.assemble(&self.inputs)
    }

    // A client's retry key names the next game input after this exact head.
    // Only physical ownership changes may intervene. The original private
    // supervisor command below still requires its precise parent and actor.
    pub(super) fn routed_retry(&self, head: &str, change: Change) -> Result<Option<Value>> {
        if change == Change::Claim {
            return Err(invalid("client_claim"));
        }
        for decision in self.history(head)? {
            let entry = &decision.vote.entry;
            if entry.change == Change::Claim {
                continue;
            }
            if entry.change != change {
                return Err(invalid("stale_head"));
            }
            return Ok(Some(decision.report(entry.actor, change, true)));
        }
        Ok(None)
    }

    pub fn prior(&self, parent: &str, change: Change) -> Result<Option<Value>> {
        if parent == self.active.head {
            self.active.check(self.record.member, &change)?;
            return Ok(None);
        }
        let prior = self
            .record
            .log
            .iter()
            .find(|choice| {
                let entry = &choice.vote.entry;
                entry.parent == parent
                    && entry.actor == self.record.member
                    && entry.change == change
            })
            .ok_or_else(|| invalid("stale_head"))?;
        Ok(Some(prior.report(self.record.member, change, true)))
    }

    fn check_slot(&self, parent: &str) -> Result<()> {
        self.healthy()?;
        if self.active.head != parent {
            return Err(invalid("stale_head"));
        }
        if self.len() >= MAX_SLOTS {
            return Err(invalid("slot_limit"));
        }
        Ok(())
    }

    pub fn start(&mut self, parent: &str) -> Result<(Ballot, Round)> {
        let ballot = self.record.round.next(self.record.member)?;
        Ok((ballot, self.prepare(parent, ballot)?))
    }

    pub fn prepare(&mut self, parent: &str, ballot: Ballot) -> Result<Round> {
        self.check_slot(parent)?;
        if self.record.round.promise(ballot)? {
            self.save()?;
        }
        Ok(self.record.round.clone())
    }

    fn simulate(&mut self, actor: Member, change: Change, destination: Member) -> Result<Entry> {
        self.record.check_profile(&change)?;
        self.trial = None;
        let mut world = match self.ready.take() {
            Some(world) => world,
            None => self.active.tape.verify().map_err(invalid)?,
        };
        let (entry, next) = self.active.run(&mut world, actor, change, destination)?;
        self.trial = Some(Trial {
            entry: entry.clone(),
            next,
            world,
        });
        Ok(entry)
    }

    pub fn nominate(&mut self, parent: &str, change: Change, peer: Member) -> Result<Entry> {
        self.check_slot(parent)?;
        self.simulate(self.record.member, change, peer)
    }

    fn review(&mut self, entry: &Entry) -> Result<()> {
        if self.trial.as_ref().is_some_and(|t| &t.entry == entry) {
            return Ok(());
        }
        if self.simulate(entry.actor, entry.change.clone(), entry.owner)? != *entry {
            return Err(invalid("entry_mismatch"));
        }
        Ok(())
    }

    pub fn accept(&mut self, vote: &Vote) -> Result<()> {
        self.check_slot(&vote.entry.parent)?;
        if !self.record.round.needs_vote(vote)? {
            return Ok(());
        }
        self.review(&vote.entry)?;
        self.record.round.accepted = Some(vote.clone());
        self.save()
    }

    /// Only a coordinator with both accepts or a pull from a configured peer
    /// can supply decisions. A stale fetch never resets an in-flight round.
    pub fn learn(&mut self, choices: &[Chosen]) -> Result<()> {
        let Some(first) = choices.first() else {
            return Ok(());
        };
        self.check_slot(&first.vote.entry.parent)?;
        if choices.len() > MAX_SLOTS - self.len() {
            return Err(invalid("slot_limit"));
        }
        if let Some(local) = &self.record.round.accepted
            && local.ballot >= first.vote.ballot
            && local.entry != first.vote.entry
        {
            return Err(invalid("conflicting_decision"));
        }
        first.validate()?;
        self.review(&first.vote.entry)?;
        let Trial {
            mut next,
            mut world,
            ..
        } = self.trial.take().ok_or_else(|| invalid("missing_trial"))?;
        for choice in &choices[1..] {
            self.record.check_profile(&choice.vote.entry.change)?;
            choice.validate()?;
            next = next.replay(&mut world, &choice.vote.entry)?;
        }
        self.active = next;
        #[cfg(feature = "region-tls")]
        {
            self.inputs = [None; 4];
        }
        self.ready = Some(world);
        self.record.log.extend_from_slice(choices);
        self.record.round = Round::default();
        self.save()
    }
}
