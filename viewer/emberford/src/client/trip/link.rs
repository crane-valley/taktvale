use super::{Pilot, Trip, USAGE, bounded, mission, open, vacant};
use crate::client::look::Look;
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::json;
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use taktvale_expedition::{
    frontier::{Button, Input, world::MAX_WORLD_SAVE},
    host::{Guest, Host, Log, Placement, Recording, Timeline, Traffic, Turn, Voyage},
};
use taktvale_host::socket::LOBBY_BUDGET;

const TURNS_PER_UPDATE: usize = 2048;

const CHECK: u32 = 60;

pub enum Party {
    Host(Host),
    Guest(Guest),
}

pub enum Message {
    Sync(u32, String),
    Turn(u32, Turn),
    End(Traffic),
    Error(String),
}

#[derive(Default)]
pub struct Drive {
    guided: bool,
    held: Input,
    tap: Button,
    stop: bool,
}

impl Drive {
    pub fn take(&mut self) -> Option<Input> {
        let tap = std::mem::take(&mut self.tap);
        let button = if tap == Button::Wait {
            self.held.button
        } else {
            tap
        };
        (!self.guided).then_some(Input {
            button,
            ..self.held
        })
    }
}

pub struct Link {
    pub input: Arc<Mutex<Drive>>,
    pub messages: Receiver<Message>,
    pub writer: Option<JoinHandle<()>>,
    pub placement: Option<Placement>,
    pub hosting: bool,
    pub players: u8,
    pub joined: bool,
    pub finished: Option<Traffic>,
    pub failure: Option<String>,
}

impl Party {
    pub fn log(&self) -> &Log {
        match self {
            Self::Host(host) => host.log(),
            Self::Guest(guest) => guest.log(),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.close()
    }
}

impl Link {
    pub fn open(party: Party, guided: bool) -> Self {
        let input = Arc::new(Mutex::new(Drive {
            guided,
            ..Drive::default()
        }));
        let (tx, messages) = mpsc::channel();
        let drive = Arc::clone(&input);
        let hosting = matches!(party, Party::Host(_));
        let placement = party.log().world().placement();
        let worker = thread::spawn(move || {
            let last = match run(party, &drive, &tx) {
                Ok(traffic) => Message::End(traffic),
                Err(e) => Message::Error(e.to_string()),
            };
            let _ = tx.send(last);
        });
        Self {
            input,
            messages,
            writer: hosting.then_some(worker),
            placement,
            hosting,
            players: 0,
            joined: false,
            finished: None,
            failure: None,
        }
    }

    fn close(&mut self) {
        self.input.lock().unwrap().stop = true;
        if self.writer.take().is_some_and(|w| w.join().is_err()) {
            self.failure = Some("The host stopped without an answer".into())
        }
    }

    pub fn marker(&self) -> u16 {
        let ended = self.finished.is_some() || self.failure.is_some();
        u16::from(self.players) << 2 | u16::from(self.joined) << 1 | u16::from(ended)
    }

    pub fn release(&self, guided: bool) {
        *self.input.lock().unwrap() = Drive {
            guided,
            ..Drive::default()
        }
    }

    fn send(&self, held: Input, tap: Button, guided: bool) {
        let mut drive = self.input.lock().unwrap();
        (drive.guided, drive.held) = (guided, held);
        if tap != Button::Wait {
            drive.tap = tap
        }
    }
}

fn sync(log: &Log, tx: &Sender<Message>) -> Result<()> {
    Ok(tx.send(Message::Sync(log.boundary(), log.game().digest()))?)
}

fn announce(log: &Log, tx: &Sender<Message>) -> Result<()> {
    for (tick, commands) in (0..).zip(log.history()) {
        let turn = Turn {
            commands,
            players: 0,
        };
        tx.send(Message::Turn(tick, turn))?
    }
    sync(log, tx)
}

fn forward(log: &Log, turns: &[Turn], tx: &Sender<Message>) -> Result<()> {
    let first = log.boundary() - turns.len() as u32;
    for (tick, turn) in (first..).zip(turns) {
        tx.send(Message::Turn(tick, *turn))?
    }
    if first / CHECK != log.boundary() / CHECK || log.done() {
        sync(log, tx)?
    }
    Ok(())
}

fn run(party: Party, input: &Mutex<Drive>, tx: &Sender<Message>) -> Result<Traffic> {
    let stopped = || input.lock().unwrap().stop;
    let order = || input.lock().unwrap().take();
    match party {
        Party::Host(mut host) => {
            let lobby = Instant::now();
            let late = || lobby.elapsed() >= LOBBY_BUDGET;
            if host.gather(|| stopped() || late())? {
                announce(host.log(), tx)?;
                let show = |log: &Log, turn| {
                    forward(log, &[turn], tx).map_err(|_| std::io::ErrorKind::BrokenPipe.into())
                };
                host.run(None, stopped, order, show)?
            } else {
                ensure!(stopped(), "The other players did not join in time")
            }
            Ok(host.finish()?.1)
        }
        Party::Guest(mut guest) => {
            announce(guest.log(), tx)?;
            while !guest.ended() && !stopped() {
                let turns = guest.next(order, stopped)?;
                forward(guest.log(), &turns, tx)?
            }
            Ok(Traffic {
                session: guest.traffic(),
                ..Traffic::default()
            })
        }
    }
}

impl Trip {
    pub fn receive(&mut self) -> Result<()> {
        let (held, tap) = (self.held(), std::mem::take(&mut self.button));
        let Some(link) = &self.link else {
            return Ok(());
        };
        if link.failure.is_some() || link.finished.is_some() {
            return Ok(());
        }
        link.send(held, tap, self.pilot == Pilot::Guide);
        if !self.catch_up(TURNS_PER_UPDATE)? {
            bail!("The party ended without a result")
        }
        Ok(())
    }

    pub fn hang_up(&mut self) -> Result<()> {
        if let Some(link) = &mut self.link {
            link.close()
        }
        self.catch_up(usize::MAX).map(drop)
    }

    fn catch_up(&mut self, turns: usize) -> Result<bool> {
        for _ in 0..turns {
            let Some(link) = &mut self.link else {
                break;
            };
            match link.messages.try_recv() {
                Ok(Message::Turn(tick, turn)) => {
                    link.players = turn.players;
                    ensure!(tick == self.at(), "The party skipped a turn");
                    self.advance(turn.commands)?
                }
                Ok(Message::Sync(tick, expected)) => {
                    link.joined = true;
                    ensure!(
                        tick == self.at() && self.game().digest() == expected,
                        "This expedition differs from the party's"
                    )
                }
                Ok(Message::End(traffic)) => {
                    link.finished = Some(traffic);
                    break;
                }
                Ok(Message::Error(e)) => {
                    link.failure = Some(e);
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(false),
            }
        }
        Ok(true)
    }
}

fn load(source: &[String]) -> Result<Log> {
    Ok(match source {
        [] => Timeline::begin(mission(&[])?, None)?,
        [flag, dir] if flag == "--world" => Log::open(Path::new(dir))?,
        [flag, file] if flag == "--mission" => {
            Timeline::begin(mission(std::slice::from_ref(file))?, None)?
        }
        [flag, file] if flag == "--resume" => {
            Recording::read(&bounded(Path::new(file), MAX_WORLD_SAVE)?)?.restore()?
        }
        _ => bail!("Use [--guide] [--record NEW] [--resume SAVE | --mission FILE | --world DIR]"),
    })
}

pub fn launch(op: &str, args: &[String], look: Look) -> Result<()> {
    let [port, number, rest @ ..] = args else {
        bail!("{USAGE}")
    };
    let (port, number) = (port.parse::<u16>()?, number.parse::<u8>()?);
    ensure!(port > 0, "Choose a port above 0");
    let hosting = op == "host";
    let (ahead, rest) = match rest {
        [flag, rest @ ..] if flag == "--ahead" && !hosting => (true, rest),
        _ => (false, rest),
    };
    let (guided, rest) = match rest {
        [flag, rest @ ..] if flag == "--guide" => (true, rest),
        _ => (false, rest),
    };
    let (out, rest) = match rest {
        [flag, file, rest @ ..] if flag == "--record" => (Some(Path::new(file)), rest),
        _ => (None, rest),
    };
    out.map_or(Ok(()), vacant)?;
    let (party, slot) = if hosting {
        let log = load(rest)?;
        ensure!(!log.done(), "This expedition is over");
        let host = Host::listen(log, port, number, true)?;
        eprintln!("Open on 127.0.0.1:{} for {number} players", host.port()?);
        (Party::Host(host), 0)
    } else {
        ensure!(rest.is_empty(), "{USAGE}");
        let guest = Guest::join(port, number, ahead, &mut None, || false)?;
        (Party::Guest(guest), number)
    };
    let mut trip = Trip::new(party.log().game().mission(), slot.into(), look)?;
    trip.pilot = if guided { Pilot::Guide } else { Pilot::Local };
    trip.link = Some(Link::open(party, guided));
    open(trip, false, |trip| leave(trip, op, slot, out))
}

fn leave(mut trip: Trip, op: &str, slot: u8, out: Option<&Path>) -> Result<()> {
    trip.hang_up()?;
    let Some(link) = &mut trip.link else {
        bail!("The party is gone")
    };
    let (joined, failure) = (link.joined, link.failure.take());
    let ended = json!({"version":1,"role":op,"slot":slot,"joined":joined,
        "traffic":link.finished,"players":link.players});
    if let Some(path) = out.filter(|_| joined) {
        trip.store(path)?
    }
    if let Some(e) = failure {
        return Err(anyhow!(
            "The party connection was lost at tick {}: {e}",
            trip.at()
        ));
    }
    let mut report = ended;
    report["run"] = trip.game().report();
    println!("{report}");
    Ok(())
}
