//! Timing only nominates a proposer. The confirmed prefix and the usual
//! two durable votes still decide every transfer and every game input.
use super::{
    Member, Result, invalid, network::Network, replica::Replica, service::Plan,
    transport::Transport,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::{
        MutexGuard,
        mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_millis(500);
const FRESH: Duration = Duration::from_secs(2);
const MISSES: u8 = 4;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pulse {
    head: String,
    slots: usize,
    accepted: bool,
    reverse: bool,
    missing: bool,
}

#[cfg(test)]
mod tests;

#[derive(Default)]
enum Recovery {
    #[default]
    Tracking,
    Paused,
    Waiting(Instant),
}

impl Recovery {
    // Witnesses on the same host may both resume before the owner's
    // follower has polled. Keep probing, but count no misses during this gap.
    fn defer(&mut self, now: Instant, owner_live: bool, grace: impl FnOnce() -> Duration) -> bool {
        let start = match self {
            Self::Tracking => return false,
            Self::Paused => now,
            Self::Waiting(start) => *start,
        };
        if !owner_live && now.saturating_duration_since(start) < grace() {
            *self = Self::Waiting(start);
            return true;
        }
        *self = Self::Tracking;
        false
    }
}

#[derive(Default)]
pub(super) struct Watch {
    recovery: Recovery,
    sampled: Option<Instant>,
    head: String,
    reached: [bool; 3],
    matched: Vec<Member>,
    misses: u8,
    pending: bool,
}

impl Watch {
    fn fresh(&self, now: Instant) -> bool {
        self.sampled
            .is_some_and(|t| now.saturating_duration_since(t) <= FRESH)
    }

    fn missing(&self, head: &str, now: Instant) -> bool {
        self.head == head && self.fresh(now) && self.misses >= MISSES
    }

    fn observe(
        &mut self,
        now: Instant,
        me: Member,
        replica: &Replica,
        transport: &Transport,
        peers: &[(Member, Option<Pulse>); 2],
    ) -> Option<Plan> {
        let owner = replica.active.owner;
        let head = &replica.active.head;
        let continuous = self.head == *head && self.fresh(now);
        let mut owner_live = me == owner;
        let mut witness = None;
        let mut recovery = None;
        let [successor, other] = owner.peers();
        self.matched.clear();
        for (peer, pulse) in peers {
            self.reached[*peer as usize] = pulse.is_some();
            let Some(pulse) = pulse else { continue };
            if !pulse.reverse {
                continue;
            }
            owner_live |= *peer == owner;
            if pulse.head != *head || pulse.slots != replica.len() {
                continue;
            }
            self.matched.push(*peer);
            if *peer == other && pulse.missing {
                witness = Some(*peer);
            }
            if pulse.accepted || replica.pending() {
                recovery = Some(*peer);
            }
        }
        let waiting = self
            .recovery
            .defer(now, owner_live, || transport.recovery_grace(owner));
        self.misses = if owner_live || waiting {
            0
        } else if continuous {
            self.misses.saturating_add(1)
        } else {
            1
        };
        let pending = self.pending && continuous;
        self.pending = recovery.is_some();
        self.sampled = Some(now);
        self.head.clone_from(head);
        if me == successor && self.misses >= MISSES {
            witness.map(Plan::Takeover)
        } else if me == owner && pending {
            // A quick restart may leave the live owner and its witness
            // with durable votes but no published decision to fetch.
            recovery.map(Plan::Recover)
        } else {
            None
        }
    }
}

impl Network {
    fn observation(&self) -> Result<Option<MutexGuard<'_, Watch>>> {
        self.watch
            .as_ref()
            .map(|m| m.lock().map_err(|_| invalid("restart_voter")))
            .transpose()
    }

    pub(super) fn pulse(&self, peer: Member) -> Result<Pulse> {
        let replica = self.local()?;
        let watch = self.observation()?;
        let now = Instant::now();
        let head = &replica.active.head;
        Ok(Pulse {
            head: head.clone(),
            slots: replica.len(),
            accepted: replica.pending(),
            // Never echo the inbound connection as proof that the configured
            // outbound route works. Manual members have no sampling loop.
            reverse: watch
                .as_ref()
                .is_none_or(|w| w.fresh(now) && w.reached[peer as usize]),
            missing: watch.is_some_and(|w| w.missing(head, now)),
        })
    }

    pub(super) fn endorse(&self, replica: &Replica, peer: Member) -> Result<bool> {
        Ok(replica.active.owner.peers() == [peer, self.me]
            && self
                .observation()?
                .is_some_and(|w| w.missing(&replica.active.head, Instant::now())))
    }

    pub(super) fn confirm_grants(&self, head: &str) -> bool {
        self.me.peers().into_iter().any(|peer| {
            self.probe(peer)
                .is_some_and(|pulse| pulse.head == head && !pulse.accepted)
        })
    }

    pub(super) fn snapshot(&self, replica: &Replica) -> Result<Value> {
        let mut status = replica.status();
        status["transport"] = json!(self.transport.name());
        if let Some(trust) = self.transport.trust_status() {
            status["voter_trust"] = trust;
        }
        if self.transport.players() {
            status["profile"] = json!("players");
            status["certificates"] = replica.active.certificates.summary();
            status["grants"] = json!(replica.active.roster.unwrap_or_default());
        }
        if let Some(watch) = self.observation()? {
            let now = Instant::now();
            status["monitor"] = if watch.fresh(now) && watch.head == replica.active.head {
                json!({"matched":watch.matched, "owner_misses":watch.misses,
                       "suspect":watch.missing(&replica.active.head, now),
                       "recovering":matches!(watch.recovery, Recovery::Waiting(_))})
            } else {
                Value::Null
            };
        }
        Ok(status)
    }

    // A small probe can succeed even when the subsequent transfer fails.
    // Prefer the longest advertised prefix, then try the other newer one.
    pub(super) fn catch_up(&self, mut sources: [(usize, Member); 2]) -> Result<bool> {
        let slots = self.local()?.len();
        sources.sort_unstable();
        if sources[1].0 <= slots {
            return Ok(false);
        }
        for (length, member) in sources.into_iter().rev() {
            if length > slots && self.pull(member).is_ok() {
                return Ok(true);
            }
        }
        // No usable prefix this pass. Do not campaign on a known stale head.
        Err(invalid("unavailable_prefix"))
    }

    fn sample(&self, stop: &Receiver<()>) -> Result<()> {
        // A local trust outage says nothing about the owner. Carrying
        // those misses into recovery can trigger an unnecessary claim.
        if !self.transport.can_probe() {
            if let Some(mut watch) = self.observation()? {
                *watch = Watch {
                    recovery: Recovery::Paused,
                    ..Watch::default()
                };
            }
            return Ok(());
        }
        let peers = self.me.peers().map(|peer| (peer, self.probe(peer)));
        if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
            return Ok(());
        }
        let sources = peers
            .each_ref()
            .map(|(m, p)| (p.as_ref().map_or(0, |p| p.slots), *m));
        if self.catch_up(sources)? {
            return Ok(());
        }
        let (head, plan) = {
            let replica = self.local()?;
            let Some(mut watch) = self.observation()? else {
                return Ok(());
            };
            let plan = watch.observe(Instant::now(), self.me, &replica, &self.transport, &peers);
            (replica.active.head.clone(), plan)
        };
        if let Some(plan) = plan {
            self.automate(&head, plan)?;
        }
        Ok(())
    }

    pub(super) fn monitor<T>(&self, supervisor: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.watch.is_none() {
            return supervisor();
        }
        thread::scope(|scope| {
            let (_lifetime, stop) = mpsc::channel();
            scope.spawn(move || {
                loop {
                    // A failed probe or interrupted round is retried from a
                    // fresh observation. Storage failures remain fail-stop.
                    let _ = self.sample(&stop);
                    if !matches!(stop.recv_timeout(PERIOD), Err(RecvTimeoutError::Timeout)) {
                        break;
                    }
                }
            });
            supervisor()
        })
    }
}
