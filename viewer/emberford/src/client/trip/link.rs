use super::{Pilot, Trip, USAGE, bounded, launch as open, mission, vacant};
use crate::client::look::Look;
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::json;
use std::{
    io::ErrorKind,
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use taktvale_action::{
    frontier::{
        Button, Input,
        crew::{Guest, Host, Log, Placement, Recording, Traffic, Turn, stamp},
        world::MAX_WORLD_SAVE,
    },
    party::LOBBY_BUDGET,
};

const TURNS_PER_UPDATE: usize = 2048;

#[derive(Clone, Copy)]
pub enum Role {
    Host { port: u16, seats: u8 },
    Join { port: u16, slot: u8, buffered: bool },
}

pub enum Message {
    Sync(u32, [u8; 32]),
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

impl Drop for Link {
    fn drop(&mut self) {
        self.close()
    }
}

impl Link {
    pub fn open(role: Role, log: Log, guided: bool) -> Self {
        let input = Arc::new(Mutex::new(Drive {
            guided,
            ..Drive::default()
        }));
        let (tx, messages) = mpsc::channel();
        let drive = Arc::clone(&input);
        let (stored, placement) = (log.stored(), log.placement());
        let worker = thread::spawn(move || {
            let last = match run(role, log, &drive, &tx) {
                Ok(Some(traffic)) => Message::End(traffic),
                Ok(None) => return,
                Err(e) => Message::Error(e.to_string()),
            };
            let _ = tx.send(last);
        });
        Self {
            input,
            messages,
            writer: stored.then_some(worker),
            placement,
            hosting: matches!(role, Role::Host { .. }),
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

fn announce(log: &Log, tx: &Sender<Message>) -> Result<()> {
    for tick in 0..log.boundary() {
        tx.send(Message::Turn(tick, log.turn(tick)?))?
    }
    Ok(tx.send(Message::Sync(log.boundary(), log.stamp()))?)
}

fn forward(log: &Log, turn: Turn, tx: &Sender<Message>) -> Result<()> {
    tx.send(Message::Turn(log.boundary() - 1, turn))?;
    if log.checkpoint() {
        tx.send(Message::Sync(log.boundary(), log.stamp()))?
    }
    Ok(())
}

fn command(input: &Mutex<Drive>) -> Option<Option<Input>> {
    let mut drive = input.lock().unwrap();
    (!drive.stop).then(|| drive.take())
}

fn run(
    role: Role,
    log: Log,
    input: &Mutex<Drive>,
    tx: &Sender<Message>,
) -> Result<Option<Traffic>> {
    match role {
        Role::Host { port, seats } => host(Host::bind(log, port, seats, true)?, seats, input, tx),
        Role::Join {
            port,
            slot,
            buffered,
        } => {
            let mut guest = if buffered {
                Guest::connect_buffered(log, port, slot)?
            } else {
                Guest::connect(log, port, slot)?
            };
            announce(guest.log(), tx)?;
            while !guest.log().done() {
                let Some(held) = command(input) else {
                    return Ok(None);
                };
                let turn = guest.advance(held)?;
                forward(guest.log(), turn, tx)?
            }
            Ok(Some(guest.traffic()))
        }
    }
}

fn host(
    mut host: Host,
    seats: u8,
    input: &Mutex<Drive>,
    tx: &Sender<Message>,
) -> Result<Option<Traffic>> {
    eprintln!("Open on 127.0.0.1:{} for {seats} players", host.port()?);
    let lobby = Instant::now();
    while !host.ready() {
        if input.lock().unwrap().stop {
            return Ok(None);
        }
        match host.wait(Duration::from_millis(100)) {
            Ok(()) => break,
            Err(e) if e.kind() == ErrorKind::TimedOut && lobby.elapsed() < LOBBY_BUDGET => {}
            Err(e) => return Err(e.into()),
        }
    }
    announce(host.log(), tx)?;
    let (first, start) = (host.log().boundary(), Instant::now());
    while !host.log().done() {
        let ticks = u64::from(host.log().boundary() - first);
        let due = Duration::from_nanos(ticks * 1_000_000_000 / 60);
        thread::sleep(due.saturating_sub(start.elapsed()));
        let Some(held) = command(input) else {
            return Ok(None);
        };
        let turn = host.advance(held)?;
        forward(host.log(), turn, tx)?
    }
    Ok(Some(host.traffic()))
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

    fn hang_up(&mut self) -> Result<()> {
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
                    let placed = link.placement;
                    link.joined = true;
                    let own = placed.map_or_else(|| stamp(self.game()), |p| p.stamp(self.game()));
                    ensure!(
                        tick == self.at() && own == expected,
                        "This expedition differs from the party's"
                    )
                }
                Ok(Message::End(traffic)) => {
                    link.finished = Some(traffic);
                    ensure!(self.game().finished(), "The party left early");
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

fn log(source: &[String], hosting: bool) -> Result<Log> {
    Ok(match source {
        [] => Log::new(mission(&[])?)?,
        [flag, dir] if flag == "--world" && hosting => Log::open(Path::new(dir))?,
        [flag, file] if flag == "--mission" => Log::new(mission(std::slice::from_ref(file))?)?,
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
    let (buffered, rest) = match rest {
        [flag, rest @ ..] if flag == "--buffered" && !hosting => (true, rest),
        _ => (false, rest),
    };
    let (role, slot) = if hosting {
        ensure!((2..=4).contains(&number), "Invite 2 to 4 players");
        let seats = number;
        (Role::Host { port, seats }, 0)
    } else {
        ensure!(number < 4, "Choose a slot from 0 to 3");
        let slot = number;
        let role = Role::Join {
            port,
            slot,
            buffered,
        };
        (role, usize::from(slot))
    };
    let (guided, rest) = match rest {
        [flag, rest @ ..] if flag == "--guide" => (true, rest),
        _ => (false, rest),
    };
    let (out, rest) = match rest {
        [flag, file, rest @ ..] if flag == "--record" => (Some(Path::new(file)), rest),
        _ => (None, rest),
    };
    let log = log(rest, hosting)?;
    ensure!(!log.done(), "This expedition is over");
    out.map_or(Ok(()), vacant)?;
    let mut trip = Trip::new(log.game().mission(), slot, look)?;
    trip.pilot = if guided { Pilot::Guide } else { Pilot::Local };
    trip.link = Some(Link::open(role, log, guided));
    let mut trip = open(trip, false, out)?;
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
