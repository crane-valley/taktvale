use super::{GUIDED, Input, LEAD, Log, SILENCE, Turn, Voyage};
use crate::frontier::Timeline;
use std::{collections::VecDeque, io, io::ErrorKind};
use taktvale_host::{
    invalid,
    session::{self, Traffic},
};

pub struct Guest {
    session: session::Guest<Timeline>,
    slot: usize,
    lead: u32,
    sent: VecDeque<u8>,
    playing: bool,
}

impl Guest {
    pub fn join(
        port: u16,
        slot: u8,
        ahead: bool,
        known: &mut Option<Log>,
        stop: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        if slot >= 4 {
            return Err(invalid("Expected a slot from 0 to 3"));
        }
        Ok(Self {
            session: session::Guest::join(port, slot + 1, known, stop)?,
            slot: slot.into(),
            lead: if ahead { LEAD } else { 0 },
            sent: VecDeque::new(),
            playing: false,
        })
    }

    pub fn log(&self) -> &Log {
        self.session.journal()
    }

    pub fn into_log(self) -> Option<Log> {
        self.session.into_journal()
    }

    pub fn players(&self) -> u8 {
        self.session.seats()
    }

    pub fn ended(&self) -> bool {
        self.session.ended()
    }

    pub fn traffic(&self) -> Traffic {
        self.session.traffic()
    }

    pub fn play(&mut self, mut order: impl FnMut() -> Option<Input>) -> io::Result<Vec<Turn>> {
        let (at, end) = (self.log().boundary(), self.log().game().mission().ticks);
        let ordered = at + self.sent.len() as u32;
        let last = if self.ended() { 0 } else { end };
        for tick in ordered..last.min(at + self.lead + 1) {
            let code = match order() {
                Some(input) => input.code().map_err(invalid)?,
                None => GUIDED,
            };
            self.session.submit(tick.into(), &[code])?;
            self.sent.push_back(code);
        }
        let (slot, sent) = (self.slot, &mut self.sent);
        let mut heeded = true;
        let news = self.session.watch(&mut |world, commands| {
            let own = match sent.pop_front() {
                Some(GUIDED) => Some(world.game().scripted()[slot]),
                Some(code) => Input::unpack(code).ok(),
                None => None,
            };
            heeded &= own == Some(commands[slot]);
        })?;
        if !heeded {
            return Err(invalid("The host did not play the input of this player"));
        }
        let players = self.session.seats();
        let turns = news.events.into_iter();
        Ok(turns
            .map(|(commands, _)| Turn { commands, players })
            .collect())
    }

    pub fn next(
        &mut self,
        mut order: impl FnMut() -> Option<Input>,
        mut stop: impl FnMut() -> bool,
    ) -> io::Result<Vec<Turn>> {
        loop {
            let turns = self.play(&mut order)?;
            self.playing |= !turns.is_empty();
            if !turns.is_empty() || self.ended() || stop() {
                return Ok(turns);
            }
            if self.playing && self.session.silence() >= SILENCE {
                return Err(ErrorKind::TimedOut.into());
            }
            self.session.wait()?;
        }
    }
}
