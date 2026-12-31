use super::{Clock, Event, Outcome, Race, Role, Store, Village, encode_input};
use crate::{Camp, Input, Reply};
use serde::Serialize;
use std::{
    io::{self, ErrorKind},
    time::{Duration, Instant},
};
use taktvale_host::{
    invalid,
    session::{self, Traffic},
};

const PATIENCE: Duration = Duration::from_secs(12);

#[derive(Debug, Default)]
pub struct News {
    pub inputs: Vec<(Input, Reply)>,
    pub outcomes: Vec<(u32, Outcome)>,
}

#[derive(Debug, Serialize)]
pub struct Update {
    pub outcome: Outcome,
    pub inputs: Vec<(Input, Reply)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race: Option<Race>,
}

pub struct Guest {
    session: session::Guest<Camp>,
    role: Role,
    clock: Clock,
    waiting: Option<(u32, Instant)>,
}

impl Guest {
    pub fn join(
        port: u16,
        role: Role,
        known: &mut Option<Store>,
        stop: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        let session = session::Guest::join(port, role.seat(), known, stop)?;
        let clock = Clock::of(session.settings())?;
        Ok(Self {
            session,
            role,
            clock,
            waiting: None,
        })
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn clock(&self) -> Clock {
        self.clock
    }

    pub fn store(&self) -> &Store {
        self.session.journal()
    }

    pub fn camp(&self) -> &Camp {
        self.store().camp()
    }

    pub fn into_store(self) -> Option<Store> {
        self.session.into_journal()
    }

    pub fn race(&self) -> Option<Race> {
        (self.clock == Clock::Race).then(|| Race::standings(self.camp(), self.session.seats()))
    }

    pub fn ended(&self) -> bool {
        self.session.ended()
    }

    pub fn traffic(&self) -> Traffic {
        self.session.traffic()
    }

    pub fn send(&mut self, input: Option<Input>) -> io::Result<u32> {
        let number = match input {
            None => self.session.sync()?,
            Some(input) if input.valid() => {
                let at = self.store().position().at;
                self.session.submit(at, &encode_input(input)?)?
            }
            Some(_) => return Err(invalid("Invalid settlement input")),
        };
        self.waiting = Some((number, Instant::now()));
        Ok(number)
    }

    pub fn wait(&self) -> io::Result<()> {
        self.session.wait()
    }

    pub fn poll(&mut self) -> io::Result<News> {
        let news = self.session.poll()?;
        if let Some((number, asked)) = self.waiting {
            if news.answers.iter().any(|&(n, _)| n == number) {
                self.waiting = None;
            } else if asked.elapsed() >= PATIENCE {
                return Err(ErrorKind::TimedOut.into());
            }
        }
        Ok(News {
            inputs: news
                .events
                .into_iter()
                .filter_map(|(event, reply)| match event {
                    Event::Input(input) => Some((input, reply)),
                    Event::Freight(_) => None,
                })
                .collect(),
            outcomes: news
                .answers
                .into_iter()
                .map(|(number, code)| Ok((number, Outcome::of(code)?)))
                .collect::<io::Result<_>>()?,
        })
    }

    pub fn request(&mut self, input: Option<Input>) -> io::Result<Update> {
        let number = self.send(input)?;
        let mut inputs = vec![];
        loop {
            let news = self.poll()?;
            inputs.extend(news.inputs);
            let answer = news.outcomes.iter().find(|(n, _)| *n == number);
            if let Some(&(_, outcome)) = answer {
                return Ok(Update {
                    outcome,
                    inputs,
                    race: self.race(),
                });
            }
            if self.ended() {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            self.wait()?;
        }
    }
}
