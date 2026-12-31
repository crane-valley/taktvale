use super::{Clock, Event, Outcome, Race, Role, Snapshot, Store, Village, decode_input, receipts};
use crate::{Camp, Input, Mode};
use std::{
    io,
    time::{Duration, Instant},
};
use taktvale_host::{
    admission::Admission,
    replication::{Feed, Scene},
    session::{Hosted, Idle, Request, Session, Taken, Terms, Traffic},
};

const SECOND: Duration = Duration::from_secs(1);
const ORDER: Duration = Duration::from_millis(100);
const RECENT: u64 = 92;
const RECEIPTS: usize = 4;

impl Hosted for Camp {
    fn show(&self, cursor: u64, to: &mut dyn FnMut(&dyn Scene)) {
        to(&Snapshot { camp: self, cursor });
    }
}

pub struct Host {
    session: Session<Camp>,
    clock: Clock,
    next_order: [Option<Instant>; 4],
    next_tick: Option<Instant>,
}

impl Host {
    pub fn listen(store: Store, port: u16, clock: Clock) -> io::Result<Self> {
        let terms = Self::terms(&store, clock)?;
        Self::with(Session::listen(store, port, terms)?, clock)
    }

    pub fn open(
        store: Store,
        clock: Clock,
        admission: Admission,
        feed: Option<Box<Feed>>,
    ) -> io::Result<Self> {
        let terms = Self::terms(&store, clock)?;
        Self::with(Session::open(store, admission, terms, feed)?, clock)
    }

    fn terms(store: &Store, clock: Clock) -> io::Result<Terms> {
        if clock == Clock::Race {
            Race::check(store.camp())?;
        }
        Ok(Terms {
            seats: clock.seats(),
            settings: clock.code(),
        })
    }

    fn with(mut session: Session<Camp>, clock: Clock) -> io::Result<Self> {
        if clock != Clock::Guided {
            let pending: Vec<_> = receipts(session.journal().camp()).collect();
            session.commit(&pending)?;
        }
        Ok(Self {
            session,
            clock,
            next_order: [None; 4],
            next_tick: None,
        })
    }

    pub fn observe(&mut self, port: u16, grace: Duration) -> io::Result<u16> {
        self.session.observe(port, grace)
    }

    pub fn store(&self) -> &Store {
        self.session.journal()
    }

    pub fn port(&self) -> io::Result<u16> {
        self.session.port()
    }

    fn race(&self) -> Race {
        Race::standings(self.store().camp(), self.session.ready())
    }

    fn commit(&mut self, input: Input) -> io::Result<()> {
        let mut events = vec![Event::Input(input)];
        if self.clock != Clock::Guided {
            let mut after = self.store().camp().clone();
            after.apply(input);
            events.extend(receipts(&after).take(RECEIPTS));
        }
        self.session.commit(&events).map(drop)
    }

    fn judge(&self, role: Role, at: u64, input: Input) -> Outcome {
        match (self.clock, role, input) {
            (_, Role::Builder(id), Input::Issue(order)) if order.id.0 == id => {}
            (Clock::Guided, Role::Builder(id), Input::Ack(key)) if key.0 == id => {}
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
        let behind = self.store().position().at - at;
        let order = match input {
            Input::Issue(order) if self.clock != Clock::Guided => order,
            _ if behind == 0 => return Outcome::Applied,
            _ => return Outcome::Stale,
        };
        let camp = self.store().camp();
        let prior = camp.lookup(order.id).map(|seen| seen.request).or_else(|| {
            let waiting = camp.pending(order.id.0)?.iter();
            waiting.copied().find(|prior| prior.id == order.id)
        });
        match prior {
            Some(prior) if prior == order => Outcome::Duplicate,
            Some(_) => Outcome::Conflict,
            None if self.clock == Clock::Race && !self.race().allows(camp, order) => {
                Outcome::Forbidden
            }
            None if behind > RECENT => Outcome::Stale,
            None if camp.next(order.id.0, order.task) != Some(order) => Outcome::OutOfOrder,
            None => Outcome::Applied,
        }
    }

    fn next(&mut self) -> Option<Taken> {
        let now = Instant::now();
        let guided = self.clock == Clock::Guided;
        let due = self.next_order;
        self.session.take(|seat, request| {
            *request == Request::Ready
                || guided
                || due[usize::from(seat - 1)].is_none_or(|due| now >= due)
        })
    }

    pub fn poll(&mut self) -> io::Result<bool> {
        let mut active = self.session.poll()?;
        self.session.show_seats(self.session.ready());
        while let Some(taken) = self.next() {
            active = true;
            let Request::Submit { at, body } = &taken.request else {
                self.session.answer(&taken, Outcome::Synced.code());
                self.session.show_seats(self.session.ready());
                continue;
            };
            let input = decode_input(body).ok();
            let Some(input) = input.filter(|_| *at <= self.store().position().at) else {
                self.session.drop_peer(taken.peer);
                continue;
            };
            let outcome = self.judge(Role::of(taken.seat), *at, input);
            if outcome == Outcome::Applied {
                self.commit(input)?;
                if self.clock != Clock::Guided {
                    self.next_order[usize::from(taken.seat - 1)] = Some(Instant::now() + ORDER);
                }
            }
            self.session.answer(&taken, outcome.code());
        }
        self.tick()?;
        Ok(active)
    }

    fn tick(&mut self) -> io::Result<()> {
        let ticking = match self.clock {
            Clock::Live => self.session.ready() != 0,
            Clock::Guided => false,
            Clock::Race => self.race().running(),
        };
        if !ticking {
            self.next_tick = None;
            return Ok(());
        }
        let now = Instant::now();
        let due = *self.next_tick.get_or_insert(now + SECOND);
        if now >= due {
            self.next_tick = Some(now + SECOND);
            self.commit(Input::Advance(60))?;
        }
        Ok(())
    }

    pub fn run(&mut self, mut stop: impl FnMut() -> bool) -> io::Result<()> {
        let mut idle = Idle::default();
        while !stop() {
            let active = self.poll()?;
            idle.rest(active, self.next_tick);
        }
        Ok(())
    }

    pub fn finish(self) -> io::Result<(Store, Traffic)> {
        self.session.finish()
    }
}
