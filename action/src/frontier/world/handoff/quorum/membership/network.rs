//! One authenticated, bounded exchange per connection. A voter never makes
//! a network call with a locked ledger.
use super::super::{
    network::{CONNECT, RPC, connections},
    transport::PoolKeys,
};
use super::{
    Acceptance, Decision, Edit, Item, Promise, Result, Site, Ticket, invalid,
    ledger::{Cursor, Ledger},
};
use crate::party::address;
use serde::{Deserialize, Serialize};
use std::{
    net::{TcpListener, TcpStream},
    sync::{Mutex, MutexGuard},
    time::Instant,
};

const LIMIT: usize = 4 << 20;

#[derive(Serialize)]
pub(super) struct Miss {
    id: u8,
    phase: &'static str,
    reason: &'static str,
}

#[derive(Default, Serialize)]
#[serde(transparent)]
pub(super) struct Misses(Vec<Miss>);

impl Misses {
    fn rejected(&mut self, peer: Site, phase: &'static str) {
        self.0.push(Miss {
            id: peer.id,
            phase,
            reason: "rejected",
        });
    }

    fn observe<T>(&mut self, peer: Site, phase: &'static str, result: Result<T>) -> Result<T> {
        use std::io::ErrorKind;
        result.inspect_err(|error| {
            let reason = match error.kind() {
                ErrorKind::TimedOut | ErrorKind::WouldBlock => "timeout",
                ErrorKind::ConnectionRefused => "refused",
                ErrorKind::InvalidData => "rejected",
                _ => "io",
            };
            self.0.push(Miss {
                id: peer.id,
                phase,
                reason,
            });
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet<T> {
    cluster: String,
    build: String,
    from: Site,
    to: Site,
    body: T,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Query {
    Cursor,
    Fetch(Cursor),
    Learn(Cursor, Vec<Decision>),
    Prepare(String, Ticket),
    Accept(Acceptance),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Reply {
    Current(Cursor),
    Suffix(Vec<Decision>),
    Promise(Promise),
    Accepted,
    Preempted(Ticket),
    Rejected,
}

pub(super) struct Node {
    pub me: Site,
    cluster: String,
    keys: PoolKeys,
    sponsor: Option<u8>,
    state: Mutex<Ledger>,
}

impl Node {
    pub fn new(keys: PoolKeys, port: u16, sponsor: Option<u8>, state: Ledger) -> Result<Self> {
        if sponsor.is_some_and(|id| !(1..=keys.count()).contains(&id) || id == keys.id) {
            return Err(invalid("invalid_sponsor"));
        }
        Ok(Self {
            me: Site { id: keys.id, port },
            keys,
            sponsor,
            cluster: state.cluster.clone(),
            state: Mutex::new(state),
        })
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Ledger>> {
        let state = self.state.lock().map_err(|_| invalid("restart_voter"))?;
        state.healthy()?;
        Ok(state)
    }

    fn packet<T>(&self, to: Site, body: T) -> Packet<T> {
        Packet {
            cluster: self.cluster.clone(),
            build: env!("ACTION_SOURCE").into(),
            from: self.me,
            to,
            body,
        }
    }

    fn check<T>(&self, packet: &Packet<T>, id: u8) -> Result<()> {
        if packet.cluster != self.cluster
            || packet.build != env!("ACTION_SOURCE")
            || packet.from.id != id
            || id == self.me.id
            || packet.from.port == 0
            || packet.to != self.me
        {
            return Err(invalid("wrong_pool_peer"));
        }
        Ok(())
    }

    fn call(&self, to: Site, query: Query) -> Result<Reply> {
        if to.port == 0 || to.id == self.me.id || !(1..=self.keys.count()).contains(&to.id) {
            return Err(invalid("wrong_pool_peer"));
        }
        let end = Instant::now() + RPC;
        let stream = TcpStream::connect_timeout(&address(to.port).into(), CONNECT)?;
        let mut channel = self.keys.connect(stream, end, to.id)?;
        channel.request(&self.packet(to, query), LIMIT, end)?;
        let packet: Packet<Reply> = channel.read(LIMIT)?;
        self.check(&packet, to.id)?;
        if packet.from != to {
            return Err(invalid("wrong_server_port"));
        }
        Ok(packet.body)
    }

    fn dispatch(&self, from: Site, query: Query) -> Result<Reply> {
        let mut ledger = self.lock()?;
        let config = &ledger.state.config;
        let voter = config.site(from.id) == Some(from);
        let introduction = self.sponsor == Some(from.id)
            && config.site(self.me.id).is_none()
            && !config.retired.contains(&self.me.id)
            && config.site(from.id).is_none()
            && !config.retired.contains(&from.id);
        match query {
            Query::Cursor if voter || introduction => Ok(Reply::Current(ledger.cursor())),
            Query::Fetch(base) => Ok(Reply::Suffix(ledger.fetch(from.id, &base)?)),
            Query::Learn(base, entries) if voter || introduction => {
                Ok(Reply::Current(ledger.learn(&base, entries)?))
            }
            Query::Prepare(parent, ballot) if voter && ballot.member == from.id => {
                if let Some(prev) = ledger.promised()
                    && prev >= ballot
                    && parent == ledger.state.game.head
                {
                    return Ok(Reply::Preempted(prev));
                }
                Ok(Reply::Promise(ledger.prepare(&parent, ballot)?))
            }
            Query::Accept(vote) if voter && vote.ballot.member == from.id => {
                ledger.accept(vote)?;
                Ok(Reply::Accepted)
            }
            _ => Err(invalid("not_voter")),
        }
    }

    pub fn listen<T>(
        &self,
        listener: TcpListener,
        supervisor: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        connections(
            listener,
            |stream| {
                let (id, mut channel) = self.keys.accept(stream)?;
                let packet: Packet<Query> = channel.read(LIMIT)?;
                self.check(&packet, id)?;
                let reply = self
                    .dispatch(packet.from, packet.body)
                    .unwrap_or(Reply::Rejected);
                channel.reply(&self.packet(packet.from, reply), LIMIT)
            },
            supervisor,
        )
    }

    pub fn sync(&self, donor: Site) -> Result<Cursor> {
        let base = self.lock()?.cursor();
        let Reply::Suffix(entries) = self.call(donor, Query::Fetch(base.clone()))? else {
            return Err(invalid("sync_refused"));
        };
        self.lock()?.learn(&base, entries)
    }

    // Check the acknowledged head even when the recipient needs no data.
    // A coordinator can offer a learner the prefix ending before admission.
    fn push(&self, to: Site, through: &Cursor) -> Result<()> {
        let Reply::Current(base) = self.call(to, Query::Cursor)? else {
            return Err(invalid("cursor_refused"));
        };
        if &base == through {
            return Ok(());
        }
        let suffix = self.lock()?.suffix(&base, through)?.to_vec();
        match self.call(to, Query::Learn(base, suffix))? {
            Reply::Current(at) if at == *through => Ok(()),
            _ => Err(invalid("sync_failed")),
        }
    }

    fn prepare(
        &self,
        head: &str,
        floor: Option<Ticket>,
    ) -> Result<(Cursor, Vec<Site>, Ticket, Promise)> {
        let mut ledger = self.lock()?;
        let ballot = ledger.next(floor)?;
        let own = ledger.prepare(head, ballot)?;
        Ok((
            ledger.cursor(),
            ledger.state.config.active.clone(),
            ballot,
            own,
        ))
    }

    // Before issuing a fresh removal, also check that a majority of the
    // survivors has the prefix. A previously accepted edit must be recovered
    // regardless of who is reachable now.
    fn ready(
        &self,
        base: &Cursor,
        voters: &[Site],
        prepared: &[Site],
        edit: &Edit,
        misses: &mut Misses,
    ) -> Result<()> {
        match edit {
            Edit::Add(site) => misses
                .observe(*site, "learner", self.push(*site, base))
                .map_err(|_| invalid("learner_not_ready")),
            Edit::Remove(out) => {
                let confirmed = |s: &Site| *s == self.me || prepared.contains(s);
                let mut survivors = voters
                    .iter()
                    .filter(|s| s.id != *out && confirmed(s))
                    .count();
                for site in voters.iter().filter(|s| s.id != *out && !confirmed(s)) {
                    if super::majority(voters.len() - 1, survivors) {
                        break;
                    }
                    if misses
                        .observe(*site, "survivor", self.push(*site, base))
                        .is_ok()
                    {
                        survivors += 1;
                    }
                }
                if !super::majority(voters.len() - 1, survivors) {
                    return Err(invalid("survivors_not_ready"));
                }
                Ok(())
            }
        }
    }

    fn gather(
        &self,
        base: &Cursor,
        voters: &[Site],
        ballot: Ticket,
        own: Promise,
        misses: &mut Misses,
    ) -> (Vec<Site>, Vec<Promise>, Option<Ticket>) {
        let mut reports = vec![own];
        let mut prepared = Vec::new();
        let mut floor = None;
        for &peer in voters {
            if peer == self.me
                || misses
                    .observe(peer, "prefix", self.push(peer, base))
                    .is_err()
            {
                continue;
            }
            let request = Query::Prepare(base.head.clone(), ballot);
            match misses.observe(peer, "prepare", self.call(peer, request)) {
                Ok(Reply::Promise(report))
                    if report.promised == Some(ballot)
                        && report.accepted.as_ref().is_none_or(|vote| {
                            vote.ballot.number != 0
                                && vote.ballot < ballot
                                && vote.entry.parent() == base.head
                                && voters.iter().any(|site| site.id == vote.ballot.member)
                        }) =>
                {
                    prepared.push(peer);
                    reports.push(report);
                    if super::majority(voters.len(), reports.len()) {
                        break;
                    }
                }
                Ok(Reply::Preempted(b)) if b >= ballot => floor = floor.max(Some(b)),
                Ok(_) => misses.rejected(peer, "prepare"),
                Err(_) => {}
            }
        }
        (prepared, reports, floor)
    }

    fn vote(
        &self,
        vote: Acceptance,
        voters: usize,
        prepared: Vec<Site>,
        misses: &mut Misses,
    ) -> Result<Decision> {
        self.lock()?.accept(vote.clone())?;
        let mut witnesses = vec![self.me.id];
        for peer in prepared {
            match misses.observe(peer, "accept", self.call(peer, Query::Accept(vote.clone()))) {
                Ok(Reply::Accepted) => witnesses.push(peer.id),
                Ok(_) => misses.rejected(peer, "accept"),
                Err(_) => {}
            }
        }
        if !super::majority(voters, witnesses.len()) {
            return Err(invalid("uncertain_vote"));
        }
        #[cfg(test)]
        crate::publication::faults::point("pool", "majority")?;
        witnesses.sort_unstable();
        Ok(Decision { vote, witnesses })
    }

    // A single supervisor drives the local proposer. Incoming peer requests
    // can preempt it at every I/O boundary. Never count a vote across heads.
    pub fn decide(
        &self,
        head: &str,
        requested: Option<Item>,
        misses: &mut Misses,
    ) -> Result<Option<Decision>> {
        let mut floor = None;
        for attempt in 0..2 {
            let (base, voters, ballot, own) = self.prepare(head, floor)?;
            let (prepared, reports, higher) = self.gather(&base, &voters, ballot, own, misses);
            if !super::majority(voters.len(), reports.len()) {
                if attempt == 0 && higher.is_some() {
                    floor = higher;
                    continue;
                }
                return Err(invalid("no_prepare_majority"));
            }
            let entry = match Promise::highest(reports)? {
                Some(prior) => prior,
                None => {
                    let Some(item) = requested else {
                        return Ok(None);
                    };
                    if let Item::Configure { edit, .. } = &item {
                        self.ready(&base, &voters, &prepared, edit, misses)?;
                    }
                    item
                }
            };
            let decision =
                self.vote(Acceptance { ballot, entry }, voters.len(), prepared, misses)?;
            let end = self.lock()?.learn(&base, vec![decision.clone()])?;
            // Notify both sides, including the outgoing voter. This is a
            // learned decision even when a notification or its reply is lost.
            let mut recipients = voters;
            if let Item::Configure {
                edit: Edit::Add(site),
                ..
            } = &decision.vote.entry
            {
                recipients.push(*site);
            }
            for peer in recipients {
                if peer != self.me {
                    let _ = misses.observe(peer, "notify", self.push(peer, &end));
                }
            }
            return Ok(Some(decision));
        }
        Err(invalid("preempted"))
    }
}
