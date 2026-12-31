use super::{GUIDED, Input, Log, Turn, Voyage};
use crate::frontier::Timeline;
use serde::Serialize;
use std::{
    io,
    time::{Duration, Instant},
};
use taktvale_host::{
    admission::Admission,
    invalid,
    replication::Feed,
    session::{self, Idle, Request, Session, Terms},
    socket::TURN_BUDGET,
};

const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);
const BEHIND: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Traffic {
    #[serde(flatten)]
    pub session: session::Traffic,
    pub fallback: [u32; 4],
}

pub struct Host {
    session: Session<Timeline>,
    invited: u8,
    player: bool,
    fallback: [u32; 4],
}

impl Host {
    pub fn listen(log: Log, port: u16, seats: u8, player: bool) -> io::Result<Self> {
        let terms = Self::terms(&log, seats, player)?;
        Ok(Self::with(
            Session::listen(log, port, terms)?,
            terms,
            player,
        ))
    }

    pub fn open(
        log: Log,
        seats: u8,
        player: bool,
        admission: Admission,
        feed: Option<Box<Feed>>,
    ) -> io::Result<Self> {
        let terms = Self::terms(&log, seats, player)?;
        let session = Session::open(log, admission, terms, feed)?;
        Ok(Self::with(session, terms, player))
    }

    fn terms(log: &Log, seats: u8, player: bool) -> io::Result<Terms> {
        if !(2..=4).contains(&seats) || log.done() {
            return Err(invalid(
                "Expected an unfinished expedition and 2 to 4 seats",
            ));
        }
        Ok(Terms {
            seats: ((1 << seats) - 1) & !u8::from(player),
            settings: 0,
        })
    }

    fn with(session: Session<Timeline>, terms: Terms, player: bool) -> Self {
        Self {
            session,
            invited: terms.seats,
            player,
            fallback: [0; 4],
        }
    }

    pub fn observe(&mut self, port: u16, grace: Duration) -> io::Result<u16> {
        self.session.observe(port, grace)
    }

    pub fn log(&self) -> &Log {
        self.session.journal()
    }

    pub fn port(&self) -> io::Result<u16> {
        self.session.port()
    }

    pub fn traffic(&self) -> Traffic {
        Traffic {
            session: self.session.traffic(),
            fallback: self.fallback,
        }
    }

    pub fn invited(&self) -> u8 {
        self.invited
    }

    pub fn connected(&self) -> u8 {
        self.session.ready()
    }

    pub fn full(&self) -> bool {
        self.connected() == self.invited
    }

    fn admit(&mut self) {
        while let Some(taken) = self
            .session
            .take(|_, request| matches!(request, Request::Ready))
        {
            self.session.answer(&taken, 0);
        }
    }

    pub fn poll(&mut self) -> io::Result<bool> {
        let active = self.session.poll()?;
        self.admit();
        self.session
            .show_seats(self.connected() | u8::from(self.player));
        Ok(active)
    }

    pub fn gather(&mut self, mut stop: impl FnMut() -> bool) -> io::Result<bool> {
        let mut idle = Idle::default();
        while !self.full() {
            if stop() {
                return Ok(false);
            }
            let active = self.poll()?;
            idle.rest(active, None);
        }
        Ok(true)
    }

    pub fn turn(
        &mut self,
        local: Option<Input>,
        mut stop: impl FnMut() -> bool,
    ) -> io::Result<Option<Turn>> {
        if self.log().done() {
            return Err(invalid("This expedition is over"));
        }
        self.poll()?;
        let guide = self.log().game().scripted();
        let mut commands = guide;
        if let Some(input) = local {
            if !self.player || !input.valid() {
                return Err(invalid("Invalid input of the host"));
            }
            commands[0] = input;
        }
        let tick = self.log().position().at;
        let deadline = Instant::now() + TURN_BUDGET;
        let mut waiting = self.connected();
        let mut late = false;
        loop {
            while let Some(taken) = self.session.take(|seat, request| {
                matches!(request, Request::Submit { .. }) && waiting & (1 << (seat - 1)) != 0
            }) {
                let slot = usize::from(taken.seat - 1);
                waiting &= !(1 << slot);
                let input = match &taken.request {
                    Request::Submit { at, body } if *at == tick => match body[..] {
                        [GUIDED] => Some(guide[slot]),
                        [code] => Input::unpack(code).ok(),
                        _ => None,
                    },
                    _ => None,
                };
                match input {
                    Some(input) => commands[slot] = input,
                    None => self.session.drop_peer(taken.peer),
                }
            }
            waiting &= self.connected();
            if waiting == 0 {
                break;
            }
            if late {
                for seat in (1..=4).filter(|seat| waiting & (1 << (seat - 1)) != 0) {
                    self.session.drop_seat(seat);
                }
                break;
            }
            if stop() {
                return Ok(None);
            }
            late = Instant::now() >= deadline;
            if !self.session.poll()? && !late {
                self.session.wait(waiting);
            }
        }
        let players = self.connected() | u8::from(self.player);
        for (slot, count) in self.fallback.iter_mut().enumerate() {
            *count += u32::from(self.invited & !players & (1 << slot) != 0);
        }
        self.session.show_seats(players);
        self.session.commit(&[commands])?;
        Ok(Some(Turn { commands, players }))
    }

    pub fn run(
        &mut self,
        until: Option<u32>,
        mut stop: impl FnMut() -> bool,
        mut order: impl FnMut() -> Option<Input>,
        mut see: impl FnMut(&Log, Turn) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut due = Instant::now();
        let mut idle = Idle::default();
        while !self.log().done() && until != Some(self.log().boundary()) && !stop() {
            let now = Instant::now();
            let alone = !self.player && self.connected() == 0;
            if alone {
                due = now;
            }
            if alone || now < due {
                let active = self.poll()?;
                idle.rest(active, (!alone).then_some(due));
                continue;
            }
            let Some(turn) = self.turn(order(), &mut stop)? else {
                break;
            };
            see(self.log(), turn)?;
            due = (due + PERIOD).max(Instant::now().checked_sub(BEHIND).unwrap_or(due));
        }
        Ok(())
    }

    pub fn finish(self) -> io::Result<(Log, Traffic)> {
        let fallback = self.fallback;
        let (log, session) = self.session.finish()?;
        Ok((log, Traffic { session, fallback }))
    }
}
