use super::*;

fn touches(player: Cell, id: u8, margin: u16) -> bool {
    let origin = [u16::from(id % 2) * SIDE, u16::from(id / 2) * SIDE];
    player
        .into_iter()
        .zip(origin)
        .all(|(p, b)| p + margin >= b && p < b + SIDE + margin)
}

impl Camp {
    fn needed(&self, id: u8, margin: u16) -> bool {
        self.players.iter().any(|p| touches(p.at, id, margin))
    }
    fn settle(&mut self, id: u8, until: u64) {
        let r = &mut self.zones[id as usize];
        let n = until - r.processed;
        if n == 0 {
            return;
        }
        r.processed = until;
        if r.mode == Mode::Unloaded {
            return;
        }
        for node in &mut self.nodes {
            let s = node.source;
            if chunk(s.at) != id || node.remaining == s.capacity {
                continue;
            }
            let total = n + u64::from(node.elapsed);
            let period = u64::from(s.period);
            let gained = (total / period).min(u64::from(s.capacity - node.remaining));
            node.remaining += gained as u8;
            self.created[s.item as usize] += gained;
            node.elapsed = if node.remaining == s.capacity {
                0
            } else {
                (total % period) as u32
            };
        }
    }
    fn switch(&mut self, id: u8, to: Mode, reply: &mut Reply) {
        let from = self.zones[id as usize].mode;
        if from == to {
            return;
        }
        self.settle(id, self.tick);
        let r = &mut self.zones[id as usize];
        if from == Mode::Unloaded {
            r.resumed = self.tick;
        }
        r.mode = to;
        reply.changes.push(Transition {
            tick: self.tick,
            chunk: id,
            from,
            to,
        });
    }
    pub(super) fn promote(&mut self, reply: &mut Reply) {
        for id in 0..4 {
            if self.zones[id as usize].mode != Mode::Unloaded && self.needed(id, 2 * REACH) {
                self.switch(id, Mode::Active, reply);
            }
        }
    }
    pub(super) fn ready(&self, from: Cell, to: Cell) -> bool {
        // Check both side chunks of a diagonal seam crossing before committing.
        [from, to, [from[0], to[1]], [to[0], from[1]]]
            .into_iter()
            .all(|at| self.zones[chunk(at) as usize].mode != Mode::Unloaded)
    }
    pub(super) fn set_mode(&mut self, id: u8, mode: Mode) -> Reply {
        if id >= 4 {
            return Reply::new(Status::Invalid);
        }
        if mode != Mode::Active
            && self.needed(id, if mode == Mode::Unloaded { 0 } else { 2 * REACH })
        {
            return Reply::new(Status::Busy);
        }
        let mut reply = Reply::new(Status::Updated);
        self.switch(id, mode, &mut reply);
        if mode != Mode::Unloaded {
            for i in 0..4 {
                self.drain(i, &mut reply);
            }
        }
        reply
    }
    pub(super) fn advance(&mut self, n: u32) -> Reply {
        if n == 0 || n > MAX_ADVANCE || self.tick + u64::from(n) > MAX_CLOCK {
            return Reply::new(Status::Invalid);
        }
        let mut reply = Reply::new(Status::Updated);
        self.promote(&mut reply);
        let next = self.tick + u64::from(n);
        let hunger = (next / 600 - self.tick / 600).min(100) as u8;
        if hunger != 0 {
            for p in &mut self.players {
                let shelter = self.buildings.iter().any(|b| {
                    b.kind != Structure::Storehouse
                        && near(p.at, b.at)
                        && self.zones[chunk(b.at) as usize].mode == Mode::Active
                });
                if !shelter {
                    p.energy = p.energy.saturating_sub(hunger);
                }
            }
        }
        self.tick = next;
        for id in 0..4 {
            let r = self.zones[id as usize];
            match r.mode {
                Mode::Low => {
                    // The only autonomous step is capped linear regrowth. Adjacent
                    // six-step batches compose exactly until another input arrives.
                    let boundary = next - (next - r.processed) % 6;
                    self.settle(id, boundary);
                }
                Mode::Active => self.settle(id, next),
                Mode::Sleep | Mode::Unloaded => {}
            }
        }
        reply
    }
}
