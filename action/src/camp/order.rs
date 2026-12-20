use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Progress {
    pub player: Id,
    pub generation: u32,
    pub highest: u32,
    pub acknowledged: u32,
    pub retained: usize,
    pub waiting: usize,
    pub next_notification: Option<Receipt>,
}

impl Account {
    fn receipt(&self, number: u32) -> Option<Receipt> {
        let last = self.highest.checked_sub(number)? as usize;
        self.history
            .len()
            .checked_sub(last + 1)
            .map(|i| self.history[i])
    }
}

impl Camp {
    pub fn progress(&self) -> [Progress; 4] {
        std::array::from_fn(|i| {
            let a = &self.accounts[i];
            Progress {
                player: i as Id + 1,
                generation: a.generation,
                highest: a.highest,
                acknowledged: a.acknowledged,
                retained: a.history.len(),
                waiting: a.waiting.len(),
                next_notification: a.acknowledged.checked_add(1).and_then(|s| a.receipt(s)),
            }
        })
    }
    pub fn pending(&self, player: Id) -> Option<&[Request]> {
        Some(&self.accounts[seat(player)?].waiting)
    }
    pub fn lookup(&self, Key(id, gen_id, n): Key) -> Option<Receipt> {
        let a = &self.accounts[seat(id)?];
        if a.generation != gen_id {
            return None;
        }
        a.receipt(n)
    }
    pub fn next(&self, player: Id, task: Task) -> Option<Request> {
        let a = &self.accounts[seat(player)?];
        let seq = a.highest.checked_add(1)?;
        if a.waiting.first().is_some_and(|r| r.id.2 == seq) {
            return None;
        }
        Some(Request {
            id: Key(player, a.generation, seq),
            task,
        })
    }
    pub(super) fn issue(&mut self, r: Request) -> Reply {
        let Key(id, g, n) = r.id;
        let Some(i) = seat(id) else {
            return Reply::new(Status::Invalid);
        };
        let a = &mut self.accounts[i];
        if n == 0 {
            return Reply::new(Status::Invalid);
        }
        if g != a.generation {
            return Reply::new(Status::Resync);
        }
        if n <= a.highest {
            let Some(prior) = a.receipt(n) else {
                return Reply::new(Status::Resync);
            };
            if prior.request != r {
                return Reply::new(Status::Conflict);
            }
            return Reply {
                status: Status::Cached,
                receipts: vec![prior],
                changes: vec![],
            };
        }
        if n - a.highest > LEAD + 1 {
            return Reply::new(Status::Resync);
        }
        match a.waiting.binary_search_by_key(&n, |v| v.id.2) {
            Ok(k) if a.waiting[k] != r => return Reply::new(Status::Conflict),
            Ok(_) => {}
            Err(k) => a.waiting.insert(k, r),
        }
        if n != a.highest + 1 {
            return Reply::new(Status::Held);
        }
        let mut reply = Reply::new(if a.highest - a.acknowledged >= HISTORY as u32 {
            Status::Backpressure
        } else {
            Status::Deferred
        });
        self.drain(i, &mut reply);
        if !reply.receipts.is_empty() {
            reply.status = Status::Committed;
        }
        reply
    }
    pub(super) fn drain(&mut self, i: usize, out: &mut Reply) {
        loop {
            let a = &self.accounts[i];
            let Some(&r) = a.waiting.first() else { break };
            if r.id.2 != a.highest + 1 || a.highest - a.acknowledged >= HISTORY as u32 {
                break;
            }
            let from = self.players[i].at;
            let result = match self.target(i, r.task) {
                Ok(at) => {
                    if !self.ready(from, at) {
                        break;
                    }
                    self.promote(out);
                    self.perform(i, r.task, at)
                }
                Err(reason) => Err(reason),
            };
            let to = self.players[i].at;
            if from != to {
                self.promote(out);
            }
            let receipt = Receipt {
                request: r,
                tick: self.tick,
                from,
                to,
                effect: result.unwrap_or_else(Effect::Refused),
            };
            let a = &mut self.accounts[i];
            a.waiting.remove(0);
            if a.history.len() == HISTORY {
                a.history.pop_front();
            }
            a.highest = r.id.2;
            a.history.push_back(receipt);
            out.receipts.push(receipt);
        }
    }
    pub(super) fn ack(&mut self, Key(id, g, n): Key) -> Reply {
        let Some(i) = seat(id) else {
            return Reply::new(Status::Invalid);
        };
        let a = &mut self.accounts[i];
        if g != a.generation {
            return Reply::new(Status::Resync);
        }
        if n == 0 || n > a.highest || n > a.acknowledged.saturating_add(1) {
            return Reply::new(Status::Invalid);
        }
        let mut reply = Reply::new(Status::Acknowledged);
        if n > a.acknowledged {
            a.acknowledged = n;
            self.drain(i, &mut reply);
        }
        reply
    }
    pub(super) fn renew(&mut self, player: Id, generation: u32) -> Reply {
        let Some(i) = seat(player) else {
            return Reply::new(Status::Invalid);
        };
        let a = &mut self.accounts[i];
        if a.generation != generation {
            return Reply::new(Status::Resync);
        }
        if a.acknowledged != a.highest || !a.waiting.is_empty() {
            return Reply::new(Status::Busy);
        }
        let Some(next) = generation.checked_add(1) else {
            return Reply::new(Status::Invalid);
        };
        *a = Account::new(next);
        Reply::new(Status::Updated)
    }
}
