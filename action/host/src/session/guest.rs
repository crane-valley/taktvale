use super::{
    Idle, Traffic, identity,
    wire::{Frame, Greeting, MAX_BODY, Message},
};
use crate::{
    invalid,
    journal::{Hash, Journal, World, event},
    socket::{TIMEOUT, address, await_news},
};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const SLICE: Duration = Duration::from_millis(10);
const BUFFER: usize = 1024 * 1024;
const PING: Duration = Duration::from_secs(5);
const PATIENCE: Duration = Duration::from_secs(60);

/// What one look at the host brought.
pub struct News<W: World> {
    pub events: Vec<(W::Event, W::Effect)>,
    /// The number of a request and the outcome that the game gave it.
    pub answers: Vec<(u32, u8)>,
}

struct Batch {
    events: Vec<u8>,
    used: usize,
    last: bool,
    stamp: Option<Hash>,
}

/// A copy of the host's world that follows every event of the host.
pub struct Guest<W> {
    stream: TcpStream,
    seat: u8,
    journal: Option<Journal<W>>,
    settings: Option<u8>,
    seats: u8,
    input: Vec<u8>,
    batch: Option<Batch>,
    behind: bool,
    output: Vec<u8>,
    numbers: u32,
    answered: u32,
    ready: Option<u32>,
    joined: bool,
    ended: bool,
    closed: bool,
    diverged: bool,
    sent: Instant,
    heard: Instant,
    traffic: Traffic,
}

impl<W: World> Guest<W> {
    /// Continues the known world, or takes its start from the host. Returns when
    /// this copy is proven and the game let the guest in. After an error `known`
    /// holds the world as far as the host sent it, unless the copies differ.
    pub fn join(
        port: u16,
        seat: u8,
        known: &mut Option<Journal<W>>,
        mut stop: impl FnMut() -> bool,
    ) -> io::Result<Self> {
        if known.as_ref().is_some_and(Journal::stored) {
            return Err(invalid("Only a host may open a stored world"));
        }
        let greeting = Greeting {
            identity: identity::<W>(),
            seat,
            known: known.as_ref().map(Journal::position),
        }
        .encode()?;
        let stream = TcpStream::connect_timeout(&address(port).into(), TIMEOUT)?;
        stream.set_nodelay(true)?;
        stream.set_nonblocking(true)?;
        let now = Instant::now();
        let mut guest = Self {
            stream,
            seat,
            journal: known.take(),
            settings: None,
            seats: 0,
            input: vec![],
            batch: None,
            behind: false,
            output: greeting.to_vec(),
            numbers: 0,
            answered: 0,
            ready: None,
            joined: false,
            ended: false,
            closed: false,
            diverged: false,
            sent: now,
            heard: now,
            traffic: Traffic::default(),
        };
        match guest.enter(&mut stop) {
            Ok(()) => Ok(guest),
            Err(error) => {
                *known = guest.into_journal();
                Err(error)
            }
        }
    }

    fn enter(&mut self, stop: &mut impl FnMut() -> bool) -> io::Result<()> {
        while !self.joined {
            if stop() {
                return Err(ErrorKind::Interrupted.into());
            }
            if self.ended {
                return Err(super::Refusal::Ended.into());
            }
            if self.silence() >= PATIENCE {
                return Err(ErrorKind::TimedOut.into());
            }
            self.poll()?;
            self.wait()?;
        }
        Ok(())
    }

    pub fn journal(&self) -> &Journal<W> {
        self.journal.as_ref().expect("a joined guest has a world")
    }

    /// The world, unless this copy broke or proved to differ from the host's.
    pub fn into_journal(self) -> Option<Journal<W>> {
        self.journal
            .filter(|journal| !self.diverged && journal.ready().is_ok())
    }

    pub fn settings(&self) -> u8 {
        self.settings.unwrap_or_default()
    }

    /// The seats that the host says are in play.
    pub fn seats(&self) -> u8 {
        self.seats
    }

    /// Whether the host ended the session and this copy proved the same end.
    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn traffic(&self) -> Traffic {
        self.traffic
    }

    /// How long the host sent nothing after everything was replayed.
    pub fn silence(&self) -> Duration {
        self.heard.elapsed()
    }

    /// Sends an input of the game for a position. Returns the number of the request.
    pub fn submit(&mut self, at: u64, body: &[u8]) -> io::Result<u32> {
        if self.seat == 0 || !(1..=MAX_BODY).contains(&body.len()) {
            return Err(invalid("Only a player may send an input, of 1 to 32 bytes"));
        }
        self.request(Message::Submit { at, body })
    }

    /// Asks for an answer after everything that the host has committed.
    pub fn sync(&mut self) -> io::Result<u32> {
        self.request(Message::Sync)
    }

    fn request(&mut self, message: Message<'_>) -> io::Result<u32> {
        if self.ended || self.closed {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        self.numbers = self
            .numbers
            .checked_add(1)
            .ok_or_else(|| invalid("Too many requests on one connection"))?;
        message.write(&mut self.output);
        let sent = self.flush().map(|()| self.numbers);
        self.over(sent)
    }

    /// Waits a moment for the host unless there is something left to replay.
    pub fn wait(&self) -> io::Result<()> {
        if self.behind || self.ended || self.closed {
            return Ok(());
        }
        await_news(&self.stream)
    }

    /// Looks once at the host, never waits and replays for a short time at most.
    pub fn poll(&mut self) -> io::Result<News<W>> {
        self.watch(&mut |_, _| Ok(()))
    }

    /// Like [`Guest::poll`]. Shows every event with the world before it. An event
    /// that `before` refuses does not enter the world, and the session is over.
    pub fn watch(
        &mut self,
        before: &mut dyn FnMut(&W, W::Event) -> io::Result<()>,
    ) -> io::Result<News<W>> {
        let news = self.look(before);
        self.over(news)
    }

    fn over<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        if result.is_err() {
            self.closed = true;
            self.batch = None;
            self.input.clear();
            self.output.clear();
        }
        result
    }

    fn look(
        &mut self,
        before: &mut dyn FnMut(&W, W::Event) -> io::Result<()>,
    ) -> io::Result<News<W>> {
        let mut news = News {
            events: vec![],
            answers: vec![],
        };
        if self.ended {
            return Ok(news);
        }
        self.receive()?;
        let until = Instant::now() + SLICE;
        let joined = self.joined;
        let mut idle = false;
        while !idle && !self.ended && self.joined == joined {
            idle = match self.batch.take() {
                Some(batch) => {
                    self.replay(batch, &mut news, before)?;
                    false
                }
                None => !self.frame(&mut news)?,
            };
            if Instant::now() >= until {
                break;
            }
        }
        self.behind = !idle;
        if self.behind {
            self.heard = Instant::now();
        }
        if self.closed {
            if idle && news.events.is_empty() && news.answers.is_empty() {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            return Ok(news);
        }
        if self.output.is_empty() && self.sent.elapsed() >= PING {
            Message::Ping.write(&mut self.output);
        }
        self.flush()?;
        Ok(news)
    }

    fn receive(&mut self) -> io::Result<()> {
        let mut chunk = [0; 16 * 1024];
        while !self.closed && self.input.len() < BUFFER {
            match self.stream.read(&mut chunk) {
                Ok(0) => self.closed = true,
                Ok(n) => {
                    self.input.extend(&chunk[..n]);
                    self.traffic.received += n as u64;
                    self.heard = Instant::now();
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn frame(&mut self, news: &mut News<W>) -> io::Result<bool> {
        let Some((frame, length)) = Frame::read(&self.input)? else {
            return Ok(false);
        };
        match (frame, self.settings, &self.journal) {
            (Frame::Refused(reason), None, _) => return Err(reason.into()),
            (Frame::Welcome(settings), None, _) => self.settings = Some(settings),
            (Frame::Start(start), Some(_), None) => {
                self.journal = Some(Journal::new(start.to_vec())?);
            }
            (Frame::Commit(commit), Some(_), Some(_)) => {
                if commit.events.is_empty() && commit.stamp.is_none() && commit.seats == self.seats
                {
                    return Err(invalid("Empty session commit"));
                }
                self.seats = commit.seats;
                self.batch = Some(Batch {
                    events: commit.events.to_vec(),
                    used: 0,
                    last: commit.last,
                    stamp: commit.stamp,
                });
            }
            (Frame::Answer { number, outcome }, Some(_), Some(_)) => {
                if number <= self.answered || number > self.numbers {
                    return Err(invalid("Unexpected session answer"));
                }
                self.answered = number;
                self.joined |= self.ready == Some(number);
                news.answers.push((number, outcome));
            }
            _ => return Err(invalid("Unexpected session frame")),
        }
        self.input.drain(..length);
        Ok(true)
    }

    fn replay(
        &mut self,
        mut batch: Batch,
        news: &mut News<W>,
        before: &mut dyn FnMut(&W, W::Event) -> io::Result<()>,
    ) -> io::Result<()> {
        let journal = self
            .journal
            .as_mut()
            .ok_or_else(|| invalid("Session commit without a world"))?;
        let rest = &batch.events[batch.used..];
        if !rest.is_empty() {
            let (bytes, later) = event(rest)?;
            before(journal.world(), W::read(bytes)?)?;
            let one = &rest[..rest.len() - later.len()];
            journal.replay(one, |_, event, effect| news.events.push((event, effect)))?;
            batch.used += one.len();
            if !self.joined {
                self.traffic.catchup += 1;
            }
        }
        if batch.used < batch.events.len() {
            self.batch = Some(batch);
            return Ok(());
        }
        let Some(stamp) = batch.stamp else {
            return Ok(());
        };
        if journal.stamp() != stamp {
            self.diverged = true;
            return Err(invalid("This copy differs from the world of the host"));
        }
        self.traffic.receipts += 1;
        if batch.last {
            Message::Receipt(stamp).write(&mut self.output);
            self.ended = true;
            self.confirm();
        } else if self.ready.is_none() {
            self.ready = Some(self.request(Message::Ready)?);
        }
        Ok(())
    }

    fn confirm(&mut self) {
        let deadline = Instant::now() + TIMEOUT;
        let mut idle = Idle::default();
        while self.flush().is_ok() && !self.output.is_empty() && Instant::now() < deadline {
            idle.rest(false, Some(deadline));
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        while !self.output.is_empty() {
            match self.stream.write(&self.output) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.output.drain(..n);
                    self.traffic.sent += n as u64;
                    self.sent = Instant::now();
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
