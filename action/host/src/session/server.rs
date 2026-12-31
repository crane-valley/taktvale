use super::{
    Hosted, Idle, Traffic, identity,
    wire::{Commit, Frame, GREETING, Greeting, MAX_COMMIT, Message, Refusal},
};
use crate::{
    admission::{Admission, Permit},
    invalid,
    journal::{Hash, Journal},
    replication::Feed,
    socket::{TIMEOUT, address, await_news},
};
use std::{
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    time::{Duration, Instant},
};

const GREETINGS: usize = 8;
const WATCHERS: usize = 4;
const WAITING: usize = 16;
const ROUND: usize = 16;
const GREETING_TIME: Duration = Duration::from_secs(2);
const STALLED: Duration = Duration::from_secs(5);
const SILENT: Duration = Duration::from_secs(30);

/// What a game offers to its guests.
#[derive(Clone, Copy, Debug)]
pub struct Terms {
    /// Seat 1 is the lowest bit. Seats end at 5.
    pub seats: u8,
    /// Told to every guest. Only the game knows its meaning.
    pub settings: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    /// The guest replayed all history and proved that it has the same state.
    Ready,
    Submit {
        at: u64,
        body: Vec<u8>,
    },
}

pub struct Taken {
    pub peer: u64,
    pub seat: u8,
    pub number: u32,
    pub request: Request,
}

enum Queued {
    Sync,
    Game(Request),
}

struct Waiting {
    stream: TcpStream,
    permit: Option<Permit>,
    opened: Instant,
    bytes: [u8; GREETING],
    used: usize,
}

struct Peer {
    id: u64,
    stream: TcpStream,
    permit: Option<Permit>,
    seat: u8,
    input: Vec<u8>,
    numbers: u32,
    requests: VecDeque<(u32, Queued)>,
    asked: bool,
    ready: bool,
    offset: usize,
    at: u64,
    answers: VecDeque<(u64, u32, u8)>,
    output: Vec<u8>,
    written: usize,
    stamped: Option<u64>,
    proven: bool,
    seats: u8,
    ended: bool,
    confirmed: bool,
    heard: Instant,
    moved: Instant,
}

struct Present<'a, W> {
    journal: &'a Journal<W>,
    seats: u8,
    ended: bool,
}

fn blocked(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}

impl Waiting {
    fn read(&mut self) -> io::Result<Option<Greeting>> {
        match self.stream.read(&mut self.bytes[self.used..]) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => self.used += n,
            Err(e) if blocked(&e) => {}
            Err(e) => return Err(e),
        }
        if self.used == GREETING {
            return Greeting::decode(&self.bytes).map(Some);
        }
        if self.opened.elapsed() >= GREETING_TIME {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(None)
    }

    fn refuse(mut self, reason: Refusal) {
        let mut out = vec![];
        Frame::Refused(reason).write(&mut out);
        let _ = self.stream.write(&out);
        let _ = self.stream.shutdown(Shutdown::Write);
    }
}

impl Peer {
    fn accept(&mut self, traffic: &mut Traffic, expected: Option<Hash>) -> io::Result<bool> {
        let now = Instant::now();
        if !self.parse(traffic, expected)? {
            let gone = match self.stream.peek(&mut [0]) {
                Ok(length) => length == 0,
                Err(e) => !blocked(&e),
            };
            if gone || self.permit.as_ref().is_some_and(Permit::closed) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            if now - self.heard >= SILENT {
                return Err(ErrorKind::TimedOut.into());
            }
            return Ok(false);
        }
        let mut chunk = [0; 1024];
        match self.stream.read(&mut chunk) {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                self.heard = now;
                traffic.received += n as u64;
                self.input.extend(&chunk[..n]);
                self.parse(traffic, expected)?;
                Ok(true)
            }
            Err(e) if blocked(&e) => {
                if now - self.heard >= SILENT {
                    return Err(ErrorKind::TimedOut.into());
                }
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    fn parse(&mut self, traffic: &mut Traffic, expected: Option<Hash>) -> io::Result<bool> {
        let mut used = 0;
        let room = loop {
            if self.requests.len() + self.answers.len() >= WAITING {
                break false;
            }
            let Some((message, length)) = Message::read(&self.input[used..])? else {
                break true;
            };
            used += length;
            let queued = match message {
                Message::Ping => continue,
                Message::Receipt(stamp) => {
                    if !self.told_the_end() || self.confirmed || Some(stamp) != expected {
                        return Err(invalid("Unexpected session receipt"));
                    }
                    self.confirmed = true;
                    traffic.receipts += 1;
                    continue;
                }
                Message::Sync => Queued::Sync,
                Message::Ready => {
                    if self.asked || !self.proven {
                        return Err(invalid("Ready without a proven history"));
                    }
                    self.asked = true;
                    Queued::Game(Request::Ready)
                }
                Message::Submit { at, body } => {
                    if self.seat == 0 || !self.ready {
                        return Err(invalid("Input without a seat"));
                    }
                    let body = body.to_vec();
                    Queued::Game(Request::Submit { at, body })
                }
            };
            self.numbers = self
                .numbers
                .checked_add(1)
                .ok_or_else(|| invalid("Too many requests on one connection"))?;
            self.requests.push_back((self.numbers, queued));
        };
        self.input.drain(..used);
        Ok(room)
    }

    fn told_the_end(&self) -> bool {
        self.ended && self.output.is_empty()
    }

    fn fill<W: Hosted>(&mut self, present: &Present<'_, W>) {
        let journal = present.journal;
        let end = journal.position().at;
        while self.output.len() < MAX_COMMIT && !self.ended {
            let answer = self.answers.front().copied();
            if let Some((at, number, outcome)) = answer
                && at == self.at
                && self.seats == present.seats
            {
                Frame::Answer { number, outcome }.write(&mut self.output);
                self.answers.pop_front();
                continue;
            }
            let until = answer.map_or(end, |(at, ..)| at);
            let (count, events) = journal.part(self.offset, until - self.at, MAX_COMMIT);
            self.at += count;
            self.offset += events.len();
            let due = self.at == end
                && (present.ended && answer.is_none()
                    || self.stamped.is_none_or(|at| end - at >= W::CHECK));
            if count == 0 && !due && self.seats == present.seats {
                break;
            }
            if due {
                self.stamped = Some(end);
            }
            self.seats = present.seats;
            self.ended = due && present.ended && answer.is_none();
            Frame::Commit(Commit {
                last: self.ended,
                seats: self.seats,
                events,
                stamp: due.then(|| journal.stamp()),
            })
            .write(&mut self.output);
            if due {
                break;
            }
        }
    }

    fn write<W: Hosted>(
        &mut self,
        present: &Present<'_, W>,
        traffic: &mut Traffic,
    ) -> io::Result<bool> {
        let now = Instant::now();
        let mut active = false;
        for _ in 0..ROUND {
            if self.output.is_empty() {
                self.fill(present);
                if self.output.is_empty() {
                    return Ok(active);
                }
                self.moved = now;
            }
            match self.stream.write(&self.output[self.written..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.written += n;
                    self.moved = now;
                    traffic.sent += n as u64;
                    active = true;
                }
                Err(e) if blocked(&e) => {
                    if now - self.moved >= STALLED {
                        return Err(ErrorKind::TimedOut.into());
                    }
                    return Ok(active);
                }
                Err(e) => return Err(e),
            }
            if self.written == self.output.len() {
                self.output.clear();
                self.written = 0;
                self.proven = self.stamped.is_some();
            }
        }
        Ok(active)
    }
}

pub struct Session<W> {
    journal: Journal<W>,
    admission: Admission,
    terms: Terms,
    identity: Hash,
    waiting: Vec<Waiting>,
    peers: Vec<Peer>,
    opened: u64,
    next: usize,
    seats: u8,
    ended: bool,
    feed: Option<Box<Feed>>,
    traffic: Traffic,
}

impl<W: Hosted> Session<W> {
    pub fn listen(journal: Journal<W>, port: u16, terms: Terms) -> io::Result<Self> {
        let listener = TcpListener::bind(address(port))?;
        listener.set_nonblocking(true)?;
        Self::open(journal, Admission::Local(listener), terms, None)
    }

    pub fn open(
        journal: Journal<W>,
        admission: Admission,
        terms: Terms,
        feed: Option<Box<Feed>>,
    ) -> io::Result<Self> {
        journal.ready()?;
        Ok(Self {
            journal,
            admission,
            terms,
            identity: identity::<W>(),
            waiting: vec![],
            peers: vec![],
            opened: 0,
            next: 0,
            seats: 0,
            ended: false,
            feed,
            traffic: Traffic::default(),
        })
    }

    pub fn observe(&mut self, port: u16, grace: Duration) -> io::Result<u16> {
        Feed::enable(&mut self.feed, &self.admission, port, grace)
    }

    pub fn journal(&self) -> &Journal<W> {
        &self.journal
    }

    pub fn port(&self) -> io::Result<u16> {
        Ok(self.admission.local_addr()?.port())
    }

    pub fn traffic(&self) -> Traffic {
        self.traffic
    }

    /// The seats whose guests are ready.
    pub fn ready(&self) -> u8 {
        self.peers
            .iter()
            .filter(|peer| peer.ready && peer.seat > 0)
            .fold(0, |seats, peer| seats | 1 << (peer.seat - 1))
    }

    /// Sets the seats that every guest is told are in play.
    pub fn show_seats(&mut self, seats: u8) {
        self.seats = seats;
    }

    fn refusal(&self, waiting: &Waiting, greeting: &Greeting) -> Option<Refusal> {
        let seat = greeting.seat;
        let offered = match &waiting.permit {
            Some(permit) => !permit.closed() && permit.seat() == seat,
            None => seat <= 5,
        };
        let mut watchers = self.peers.iter().filter(|peer| peer.seat == 0);
        if greeting.identity != self.identity {
            Some(Refusal::Build)
        } else if self.ended {
            Some(Refusal::Ended)
        } else if !offered || seat > 0 && self.terms.seats & (1 << (seat - 1)) == 0 {
            Some(Refusal::Seat)
        } else if seat == 0 && watchers.nth(WATCHERS - 1).is_some() {
            Some(Refusal::Full)
        } else if seat > 0 && self.peers.iter().any(|peer| peer.seat == seat) {
            Some(Refusal::Taken)
        } else {
            None
        }
    }

    fn admit(&mut self, waiting: Waiting, greeting: Greeting) -> bool {
        let offset = match self.refusal(&waiting, &greeting) {
            Some(refusal) => Err(refusal),
            None => match greeting.known {
                Some(position) => self.journal.since(position).ok_or(Refusal::History),
                None => Ok(0),
            },
        };
        let offset = match offset {
            Ok(offset) => offset,
            Err(refusal) => {
                waiting.refuse(refusal);
                return false;
            }
        };
        let mut output = vec![];
        Frame::Welcome(self.terms.settings).write(&mut output);
        if greeting.known.is_none() {
            Frame::Start(self.journal.start()).write(&mut output);
        }
        let at = greeting.known.map_or(0, |position| position.at);
        let now = Instant::now();
        self.opened += 1;
        self.traffic.joined += 1;
        self.traffic.received += GREETING as u64;
        self.traffic.catchup += self.journal.position().at - at;
        self.peers.push(Peer {
            id: self.opened,
            stream: waiting.stream,
            permit: waiting.permit,
            seat: greeting.seat,
            input: vec![],
            numbers: 0,
            requests: VecDeque::new(),
            asked: false,
            ready: false,
            offset,
            at,
            answers: VecDeque::new(),
            output,
            written: 0,
            stamped: None,
            proven: false,
            seats: self.seats,
            ended: false,
            confirmed: false,
            heard: now,
            moved: now,
        });
        true
    }

    fn greet(&mut self) -> io::Result<bool> {
        let mut active = false;
        while self.waiting.len() < GREETINGS {
            match self.admission.accept() {
                Ok((stream, permit)) => {
                    active = true;
                    let set = stream.set_nonblocking(true);
                    if set.and_then(|()| stream.set_nodelay(true)).is_ok() {
                        self.waiting.push(Waiting {
                            stream,
                            permit,
                            opened: Instant::now(),
                            bytes: [0; GREETING],
                            used: 0,
                        });
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::Interrupted
                            | ErrorKind::ConnectionAborted
                            | ErrorKind::ConnectionReset
                    ) =>
                {
                    self.traffic.rejected += 1;
                }
                Err(e) => return Err(e),
            }
        }
        for mut waiting in std::mem::take(&mut self.waiting) {
            let joined = match waiting.read() {
                Ok(None) => {
                    self.waiting.push(waiting);
                    continue;
                }
                Ok(Some(greeting)) => self.admit(waiting, greeting),
                Err(_) => false,
            };
            active = true;
            self.traffic.rejected += u32::from(!joined);
        }
        Ok(active)
    }

    /// Looks once at every socket and never waits. Returns whether anything moved.
    pub fn poll(&mut self) -> io::Result<bool> {
        self.journal.ready()?;
        let joined = self.greet()?;
        let active = self.serve();
        if let Some(feed) = &mut self.feed {
            let at = self.journal.position().at;
            self.journal.world().show(at, &mut |scene| feed.poll(scene));
        }
        Ok(joined | active)
    }

    fn keep(&mut self, mut look: impl FnMut(&mut Peer, &mut Traffic) -> io::Result<bool>) -> bool {
        let mut active = false;
        let traffic = &mut self.traffic;
        self.peers.retain_mut(|peer| match look(peer, traffic) {
            Ok(moved) => {
                active |= moved;
                true
            }
            Err(_) => {
                traffic.lost += u32::from(!peer.confirmed);
                false
            }
        });
        active
    }

    fn serve(&mut self) -> bool {
        let expected = self.ended.then(|| self.journal.stamp());
        let heard = self.keep(|peer, traffic| peer.accept(traffic, expected));
        heard | self.flush()
    }

    fn flush(&mut self) -> bool {
        let peers = std::mem::take(&mut self.peers);
        let mut active = false;
        let present = Present {
            journal: &self.journal,
            seats: self.seats,
            ended: self.ended,
        };
        for mut peer in peers {
            match peer.write(&present, &mut self.traffic) {
                Ok(moved) => {
                    active |= moved;
                    self.peers.push(peer);
                }
                Err(_) => self.traffic.lost += u32::from(!peer.confirmed),
            }
        }
        active
    }

    /// Waits a moment for news of the first guest in one of these seats.
    pub fn wait(&mut self, seats: u8) {
        let awaited = |peer: &&Peer| peer.seat > 0 && seats & (1 << (peer.seat - 1)) != 0;
        if let Some(peer) = self.peers.iter().find(awaited)
            && await_news(&peer.stream).is_err()
        {
            self.drop_peer(peer.id);
        }
    }

    /// Takes the oldest request of one guest that the game wants now. Guests take turns.
    pub fn take(&mut self, mut wanted: impl FnMut(u8, &Request) -> bool) -> Option<Taken> {
        let at = self.journal.position().at;
        for step in 0..self.peers.len() {
            let index = (self.next + step) % self.peers.len();
            let peer = &mut self.peers[index];
            while let Some((number, Queued::Sync)) = peer.requests.front() {
                peer.answers.push_back((at, *number, 0));
                peer.requests.pop_front();
            }
            if let Some((number, Queued::Game(request))) =
                peer.requests.pop_front_if(|(_, queued)| match queued {
                    Queued::Game(request) => wanted(peer.seat, request),
                    Queued::Sync => false,
                })
            {
                self.next = index + 1;
                return Some(Taken {
                    peer: peer.id,
                    seat: peer.seat,
                    number,
                    request,
                });
            }
        }
        None
    }

    /// Answers a request after everything that is committed now. An answer to
    /// [`Request::Ready`] lets the guest submit.
    pub fn answer(&mut self, taken: &Taken, outcome: u8) {
        let at = self.journal.position().at;
        if let Some(peer) = self.peers.iter_mut().find(|peer| peer.id == taken.peer) {
            peer.ready |= taken.request == Request::Ready;
            peer.answers.push_back((at, taken.number, outcome));
        }
    }

    pub fn drop_peer(&mut self, id: u64) {
        let before = self.peers.len();
        self.peers.retain(|peer| peer.id != id);
        self.traffic.lost += (before - self.peers.len()) as u32;
    }

    pub fn drop_seat(&mut self, seat: u8) {
        if let Some(peer) = self.peers.iter().find(|peer| peer.seat == seat) {
            self.drop_peer(peer.id);
        }
    }

    /// Stores the events and then sends them. After an error only opening the
    /// world again tells whether it holds them, and no guest has seen them.
    pub fn commit(&mut self, events: &[W::Event]) -> io::Result<Vec<W::Effect>> {
        let effects = self.journal.append(events)?;
        self.flush();
        Ok(effects)
    }

    /// Tells every guest the end and waits a limited time for their receipts.
    pub fn finish(mut self) -> io::Result<(Journal<W>, Traffic)> {
        self.journal.ready()?;
        self.ended = true;
        let deadline = Instant::now() + TIMEOUT;
        let mut idle = Idle::default();
        loop {
            let joined = self.greet().unwrap_or_default();
            let active = joined | self.serve();
            for peer in &mut self.peers {
                peer.requests.clear();
            }
            self.peers.retain(|peer| !peer.confirmed);
            if self.peers.is_empty() || Instant::now() >= deadline {
                break;
            }
            idle.rest(active, Some(deadline));
        }
        self.traffic.lost += self.peers.len() as u32;
        if let Some(feed) = &mut self.feed {
            let at = self.journal.position().at;
            self.journal
                .world()
                .show(at, &mut |scene| feed.finish(scene));
        }
        Ok((self.journal, self.traffic))
    }
}
