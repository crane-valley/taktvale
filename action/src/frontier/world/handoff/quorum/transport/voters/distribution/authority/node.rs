//! Each manager can propose. Progress requires its own durable vote and
//! one peer. No network operation holds the store lock.
use super::*;
use crate::party::address;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    net::{TcpListener, TcpStream},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

struct Manager {
    server: Publisher,
    client: Client,
    ports: [u16; 3],
    store: Mutex<Store>,
    proposer: Mutex<()>,
}

struct Survey {
    observed: Vec<(usize, Observation)>,
    current: Head,
}

// Observe a stalled slot twice before interrupting a live proposal. Give
// the lowest reachable holder of an accepted value the first attempt.
// A peer that only accepts incoming connections must not block recovery.
#[derive(Default)]
struct Recovery {
    slot: Option<(u32, Ballot)>,
    polls: usize,
}

impl Recovery {
    fn ready(&mut self, view: &Survey, number: usize, local: Option<Ballot>) -> bool {
        let revision = view.current.policy.revision;
        let pending = local.map(|v| (number, v)).into_iter().chain(
            view.observed
                .iter()
                .filter(|(_, o)| o.at.revision == revision)
                .filter_map(|(n, o)| o.pending.map(|b| (*n, b))),
        );
        let slot = pending.clone().map(|(_, v)| (revision, v)).max();
        if self.slot != slot || view.observed.is_empty() {
            self.slot = slot;
            self.polls = 0;
            return false;
        }
        let Some(preferred) = pending.map(|(n, _)| n).min() else {
            return false;
        };
        self.polls += 1;
        let delay = if preferred == number { 1 } else { 2 + number };
        if self.polls < delay {
            return false;
        }
        self.polls = 0;
        true
    }
}

impl Manager {
    fn local(&self) -> Result<MutexGuard<'_, Store>> {
        self.store.lock().map_err(|_| invalid("restart_manager"))
    }

    fn exchange(&self, slot: usize, end: Instant, request: &PeerRequest) -> Result<PeerReply> {
        let end = end.min(Instant::now() + Duration::from_millis(900));
        let mut channel = connect(&self.client, self.ports[slot], slot, end)?;
        channel.request(
            &Message {
                management: self.server.feed.id(),
                request,
            },
            LIMIT_RPC,
            end,
        )?;
        channel.read(LIMIT_RPC)
    }

    fn peers(&self, request: PeerRequest) -> impl Iterator<Item = (usize, PeerReply)> {
        query_all(|i, end| {
            if i + 1 == self.server.number {
                return None;
            }
            self.exchange(i, end, &request)
                .ok()
                .map(|reply| (i + 1, reply))
        })
        .into_iter()
        .flatten()
    }

    fn peer(&self, origin: usize, request: PeerRequest) -> Result<PeerReply> {
        let mut store = self.local()?;
        match request {
            PeerRequest::Observe(parent) => {
                let s = store.read()?;
                let at = s.head.at()?;
                Ok(PeerReply::Observed(Observation {
                    newer: (at.revision > parent.revision).then(|| Box::new(s.head.clone())),
                    at,
                    promise: s.promise,
                    pending: s.accepted.as_ref().map(|a| a.ballot),
                }))
            }
            PeerRequest::Prepare(parent, ballot) if ballot.manager == origin => Ok(
                PeerReply::Promised(store.prepare(&parent, ballot)?.map(Box::new)),
            ),
            PeerRequest::Accept(vote) if vote.ballot.manager == origin => {
                store.accept(*vote)?;
                Ok(PeerReply::Accepted)
            }
            PeerRequest::Learn(head) => {
                Ok(PeerReply::Learned(store.learn(*head, &self.server.feed)?))
            }
            _ => Err(invalid("wrong_manager_ballot")),
        }
    }

    fn survey(&self) -> Result<Survey> {
        let at = self.local()?.read()?.head.at()?;
        let mut observed: Vec<_> = self
            .peers(PeerRequest::Observe(at))
            .filter_map(|(n, r)| match r {
                PeerReply::Observed(o) => Some((n, o)),
                _ => None,
            })
            .collect();
        let mut store = self.local()?;
        if let Some((_, remote)) = observed.iter_mut().max_by_key(|(_, o)| o.at.revision)
            && remote.at.revision > store.read()?.head.policy.revision
        {
            let next = remote
                .newer
                .take()
                .ok_or_else(|| invalid("missing_manager_head"))?;
            store.learn(*next, &self.server.feed)?;
        }
        let current = store.read()?.head.clone();
        drop(store);
        // Repair a peer even if it cannot initiate a connection back to us.
        if observed
            .iter()
            .any(|(_, o)| o.at.revision < current.policy.revision)
        {
            self.announce(&current)?;
        }
        Ok(Survey { observed, current })
    }

    fn announce(&self, head: &Head) -> Result<Vec<usize>> {
        let at = head.at()?;
        let mut learned = vec![self.server.number];
        for (peer, reply) in self.peers(PeerRequest::Learn(Box::new(head.clone()))) {
            if matches!(reply, PeerReply::Learned(position) if position==at) {
                learned.push(peer);
            }
        }
        if learned.len() < 2 || self.local()?.read()?.head.at()? != at {
            return Err(invalid("trust_decision_unconfirmed"));
        }
        learned.sort_unstable();
        Ok(learned)
    }

    // A fresh local promise precedes any outgoing prepare. A restart
    // therefore cannot issue the same ballot for a second proposed value.
    fn propose(&self, view: Survey, requested: Option<Change>) -> Result<Head> {
        let at = view.current.at()?;
        let remote = view
            .observed
            .iter()
            .filter_map(|(_, o)| o.promise)
            .map(|b| b.round)
            .max()
            .unwrap_or(0);
        let (ballot, mut prior) = {
            let mut store = self.local()?;
            let latest = store.read()?.promise.map_or(0, |b| b.round).max(remote);
            let ballot = Ballot {
                round: latest
                    .checked_add(1)
                    .ok_or_else(|| invalid("manager_limit"))?,
                manager: self.server.number,
            };
            (ballot, store.prepare(&at, ballot)?)
        };
        let mut promised = false;
        for (_, reply) in self.peers(PeerRequest::Prepare(at, ballot)) {
            if let PeerReply::Promised(vote) = reply {
                promised = true;
                if let Some(vote) = vote
                    && prior.as_ref().is_none_or(|p| vote.ballot > p.ballot)
                {
                    prior = Some(*vote);
                }
            }
        }
        if !promised {
            return Err(invalid("no_management_quorum"));
        }
        let vote = match prior {
            Some(vote) => Vote { ballot, ..vote },
            None => Vote::fresh(ballot, requested.ok_or_else(|| invalid("no_pending_vote"))?),
        };
        let next = view.current.replay(&vote)?;
        self.local()?.accept(vote.clone())?;
        if !self
            .peers(PeerRequest::Accept(Box::new(vote)))
            .any(|(_, reply)| matches!(reply, PeerReply::Accepted))
        {
            return Err(invalid("trust_decision_unconfirmed"));
        }
        self.local()?.learn(next.clone(), &self.server.feed)?;
        Ok(next)
    }

    fn decide(&self, command: Change) -> Result<Outcome> {
        let _guard = self
            .proposer
            .try_lock()
            .map_err(|_| invalid("manager_busy"))?;
        let view = self.survey()?;
        if view.observed.is_empty() {
            return Err(invalid("no_management_quorum"));
        }
        let at = view.current.at()?;
        let repeated = command.parent.revision < at.revision;
        let current = if repeated {
            view.current
        } else {
            if at.revision < command.parent.revision {
                return Err(invalid("manager_behind"));
            }
            if command.parent != at {
                return Ok(Outcome::Conflict);
            }
            if view.current.advance(&command).is_err() {
                return Ok(Outcome::Invalid);
            }
            self.propose(view, Some(command.clone()))?
        };
        let learned_by = self.announce(&current)?;
        let Some(decision) = current.recorded(&command) else {
            return Ok(Outcome::Conflict);
        };
        Ok(Outcome::Confirmed {
            decision,
            current: current.at()?,
            learned_by,
            repeated,
        })
    }

    fn maintain(&self, recovery: &mut Recovery) -> Result<Vec<usize>> {
        let view = self.survey()?;
        let peers = view.observed.iter().map(|(n, _)| *n).collect::<Vec<_>>();
        let pending = self.local()?.read()?.accepted.as_ref().map(|v| v.ballot);
        if recovery.ready(&view, self.server.number, pending)
            && let Ok(_guard) = self.proposer.try_lock()
        {
            let head = self.propose(view, None)?;
            self.announce(&head)?;
        }
        Ok(peers)
    }

    fn status(&self, report: &mut Value) {
        let Ok(store) = self.local() else {
            report["available"] = json!(false);
            return;
        };
        let Ok(state) = store.read() else {
            report["available"] = json!(false);
            return;
        };
        report["available"] = json!(true);
        report["revision"] = json!(state.head.policy.revision);
        report["digest"] = json!(state.head.at().ok().map(|at| at.digest));
        report["promised"] = json!(state.promise);
        report["accepted"] = json!(state.accepted.as_ref().map(|v| v.ballot));
    }

    fn public(&self, at: Option<Position>, checkpoint: bool) -> Result<Answer> {
        let store = self.local()?;
        let state = store.read()?;
        // A majority may have accepted a change before anyone announced it.
        // A manager with such a vote cannot attest to a cutover position.
        if checkpoint && state.accepted.is_some() {
            return Ok(Answer::Refused);
        }
        let policy = &state.head.policy;
        let position = policy.position()?;
        if at.as_ref() == Some(&position) {
            return Ok(Answer::Current(position));
        }
        let raw =
            String::from_utf8(policy.encode()?).map_err(|_| invalid("invalid_voter_trust"))?;
        Ok(Answer::Snapshot(raw))
    }

    fn handle(&self, tcp: TcpStream) -> Result<()> {
        let (caller, mut channel) = self.server.accept(tcp)?;
        match caller {
            Caller::Manager(peer) if peer != self.server.number => {
                let msg: Message<PeerRequest> = channel.read(LIMIT_RPC)?;
                if msg.management != self.server.feed.id() {
                    return Err(invalid("wrong_management_group"));
                }
                let reply = self
                    .peer(peer, msg.request)
                    .unwrap_or(PeerReply::Unavailable);
                channel.reply(&reply, LIMIT_RPC)
            }
            Caller::Reader(_) | Caller::Operator(_) => {
                let msg: Message<Request> =
                    channel.read(if matches!(caller, Caller::Reader(_)) {
                        POLL
                    } else {
                        LIMIT_EDIT
                    })?;
                if msg.management != self.server.feed.id() {
                    return Err(invalid("wrong_management_group"));
                }
                match msg.request {
                    Request::Read(at) => {
                        let reply = self.public(at, false).unwrap_or(Answer::Refused);
                        channel.reply(&reply, RESPONSE)
                    }
                    Request::Checkpoint if matches!(caller, Caller::Operator(_)) => {
                        let reply = self.public(None, true).unwrap_or(Answer::Refused);
                        channel.reply(&reply, RESPONSE)
                    }
                    Request::Decide(command) if matches!(caller, Caller::Operator(_)) => {
                        let reply = self.decide(*command).unwrap_or(Outcome::Unavailable);
                        channel.reply(&reply, LIMIT_EDIT)
                    }
                    _ => Err(invalid("wrong_manager_role")),
                }
            }
            _ => Err(invalid("wrong_manager_role")),
        }
    }
}

/// Run one fixed member. Its identity selects both its listener and vote.
pub fn serve_manager(
    dir: &Path,
    ports: [u16; 3],
    identity: &Path,
    poll_ms: u64,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    validate_routes(&ports, poll_ms)?;
    let server = Publisher::open(identity)?;
    let client = Client::open(identity)?;
    let number = server.number;
    if client.caller != Caller::Manager(number) || server.feed.id() != client.feed.id() {
        return Err(invalid("expected_manager"));
    }
    let port = ports[number - 1];
    let listener = TcpListener::bind(address(port))?;
    let files = Store::open(dir, &server.feed, number)?;
    let node = Manager {
        server,
        client,
        ports,
        store: Mutex::new(files),
        proposer: Mutex::new(()),
    };
    let base = json!({"role":"manager","manager":number,"management":node.server.feed.id(),
        "transport":"mtls-1.3","port":port,"ports":ports,"poll_ms":poll_ms});
    let mut recovery = Recovery::default();
    connections(
        listener,
        |tcp| node.handle(tcp),
        || {
            periodic(
                input,
                output,
                poll_ms,
                base.clone(),
                || {
                    let mut report = base.clone();
                    let sample = node.maintain(&mut recovery);
                    report["refresh_ok"] = json!(sample.is_ok());
                    report["peers"] = json!(sample.unwrap_or_default());
                    report
                },
                |report| node.status(report),
            )
        },
    )
}
