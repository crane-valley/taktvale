//! Use the expedition wire format and clock. No frame or camera can commit an input.
mod drill;
pub(crate) use drill::Drill;

use super::{
    Playback, Take,
    branch::{self, Orders},
    bytes, digest,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Write},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use taktvale_action::{
    frontier::{
        Input, Stage,
        crew::{Guest, Host, Log, Recording, Traffic, Turn},
    },
    party::LOBBY_BUDGET,
};

#[derive(Clone, Copy)]
enum Role {
    Host { port: u16, seats: u8 },
    Join { port: u16, slot: u8 },
    Buffered { port: u16, slot: u8 },
}
impl Role {
    fn seat(self) -> usize {
        match self {
            Self::Host { .. } => 0,
            Self::Join { slot, .. } | Self::Buffered { slot, .. } => slot as usize,
        }
    }
}

enum Mode {
    Live,
    Smoke,
    Guide,
    Plan(Orders),
}

/// A local host can publish its bound port and keep the file lease through play.
pub(crate) type Listen = Box<dyn FnOnce(u16, Option<u32>) -> Result<File> + Send + Sync>;

pub struct Job {
    pub(crate) listen: Option<Listen>,
    role: Role,
    mode: Mode,
    prefix: Recording,
    output: String,
    until: Option<u32>,
    fast: bool,
    expedition: bool,
}

pub trait Observer {
    fn ready(&mut self, _log: &Log) {}
    fn command(&mut self, _t: u32, _stage: Stage) -> Option<Input> {
        None
    }
    fn committed(&mut self, _log: &Log, _turn: Turn) {}
}
impl Observer for () {}

#[derive(Default)]
pub struct Cancel {
    stopped: AtomicBool,
}
impl Cancel {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub fn request(&self) {
        self.stopped.store(true, Ordering::Release);
    }
}

pub(super) fn point(take: &Take, resume: bool) -> Result<Recording> {
    let at = take
        .opening(resume)
        .context("Expected a recorded encounter")?;
    let mut tape = Playback::new(take)?;
    tape.seek(take, at)?;
    ensure!(
        !tape.trip.game().finished(),
        "No turns remain at this boundary"
    );
    Ok(Recording::capture(tape.trip, take.placement)?)
}

pub fn entry(take: &Take, path: &str) -> Result<Value> {
    let recording = point(take, false)?;
    let save = recording.local();
    let data = serde_json::to_vec(&recording)?;
    branch::write(&mut File::create_new(path)?, &data)?;
    let mut report = json!({"version":1,"entry":save.tick,"source":save.source,"trace":save.trace,
        "state":save.state,"save_sha256":digest(&data)});
    crate::take::describe_world(&mut report, &recording);
    Ok(report)
}

impl Job {
    pub fn parse(take: &Take, op: &str, args: &[String]) -> Result<Self> {
        let [port, n, output, tail @ ..] = args else {
            bail!("Expected port, seats or slot, and new save")
        };
        let port = port.parse::<u16>()?;
        let n = n.parse::<u8>()?;
        let (buffered, tail) = match tail {
            [flag, more @ ..] if flag == "--buffered" && op == "join" => (true, more),
            rest => (false, rest),
        };
        let role = match op {
            "host" if (2..=4).contains(&n) => Role::Host { port, seats: n },
            "join" if port != 0 && n < 4 && buffered => Role::Buffered { port, slot: n },
            "join" if port != 0 && n < 4 => Role::Join { port, slot: n },
            _ => bail!("Host 2 to 4 seats or join slot 0 to 3 on a nonzero port"),
        };
        let prefix = point(take, true)?;
        let (mode, tail) = match tail {
            [flag, t @ ..] if flag == "--guide" => (Mode::Guide, t),
            [flag, t @ ..] if flag == "--smoke" => (Mode::Smoke, t),
            [flag, path, t @ ..] if flag == "--orders" && !buffered => (
                Mode::Plan(Orders::read(take, role.seat(), &bytes(path, 16384)?)?),
                t,
            ),
            _ => (Mode::Live, tail),
        };
        let (until, tail) = match tail {
            [flag, stop, t @ ..] if flag == "--until" => {
                let t_stop = stop.parse::<u32>()?;
                ensure!(
                    prefix.local().tick < t_stop && t_stop <= prefix.local().mission.ticks,
                    "Expected a later boundary within the mission"
                );
                (Some(t_stop), t)
            }
            _ => (None, tail),
        };
        let fast = tail == ["--fast"];
        ensure!(
            tail.is_empty()
                || (fast
                    && matches!(role, Role::Host { .. })
                    && matches!(mode, Mode::Plan(_) | Mode::Guide)),
            "Only a headless host accepts --fast. Check option order"
        );
        ensure!(
            !output.is_empty()
                && !output.starts_with("--")
                && !std::path::Path::new(output).try_exists()?,
            "Choose a new save for this seat"
        );
        Ok(Self {
            listen: None,
            role,
            mode,
            output: output.clone(),
            prefix,
            until,
            fast,
            expedition: take.marks.route.is_some(),
        })
    }
    pub fn headless(&self) -> bool {
        matches!(self.mode, Mode::Guide | Mode::Plan(_))
    }
    pub fn seat(&self) -> usize {
        self.role.seat()
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn smoke(&self) -> bool {
        matches!(self.mode, Mode::Smoke)
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn departure(&self) -> bool {
        self.expedition && self.prefix.local().tick == 0
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn boundary(&self) -> u32 {
        self.prefix.local().tick
    }

    pub fn run(mut self, stop: &Cancel, observer: &mut impl Observer) -> Result<Value> {
        let log = self.prefix.restore()?;
        let mut file = File::create_new(&self.output).context("Choose a fresh party save")?;
        let peer = match Peer::open(log, self.role) {
            Ok(p) => p,
            Err(e) => {
                branch::write(&mut file, &serde_json::to_vec(&self.prefix)?)?;
                return Err(e);
            }
        };
        let _lease = match (self.listen.take(), &peer) {
            (Some(invite), Peer::Host(host)) => Some(invite(host.port()?, self.until)?),
            (None, _) => None,
            _ => bail!("Only a host can open a lobby"),
        };
        self.connected(stop, observer, file, peer)
    }

    fn connected(
        self,
        stop: &Cancel,
        observer: &mut impl Observer,
        mut file: File,
        mut peer: Peer,
    ) -> Result<Value> {
        let mut record = Record::default();
        let outcome = self.play(&mut peer, stop, observer, &mut record);
        // The worker owns the last admitted row, even when painting falls behind.
        let log = peer.log();
        let recording = log.recording()?;
        let save = recording.local();
        let data = serde_json::to_vec(&recording)?;
        branch::write(&mut file, &data)?;
        outcome?;
        let verified = Recording::read(&data)?.restore()?;
        ensure!(
            verified.recording()? == recording,
            "The local party save did not replay"
        );
        let game = verified.game();
        let fight = game.hunt().state();
        let why = if log.done() {
            "finished"
        } else if self.until == Some(save.tick) {
            "limit"
        } else if peer.paused() {
            "host_pause"
        } else {
            "closed"
        };
        let mut report = json!({
            "version":1,"role":if matches!(self.role,Role::Host{..}){"host"}else{"join"},
            "seat":self.seat(),"prefix":self.prefix.local().tick,"joined":record.joined,
            "driver":match self.mode {Mode::Guide=>"guide",Mode::Plan(_)=>"orders",Mode::Live=>"live",Mode::Smoke=>"smoke"},
            "fast_host":self.fast, "submitted":record.submitted,"players":record.players,
            "stop":why,"traffic":peer.traffic(),"source":save.source,"save_sha256":digest(&data),
            "end":{"boundary":save.tick,"stage":game.state().stage,"finished":log.done(),
                "state":save.state,"trace":save.trace,"hp":fight.members.map(|m|m.hp),
                "guardian_hp":fight.boss.hp,"rewards":fight.members.map(|m|m.rewards)}
        });
        if matches!(self.role, Role::Buffered { .. }) {
            report["buffered"] = json!(true);
        }
        crate::take::describe_world(&mut report, &recording);
        Ok(report)
    }

    fn play(
        &self,
        peer: &mut Peer,
        stop: &Cancel,
        observer: &mut impl Observer,
        record: &mut Record,
    ) -> Result<()> {
        if !peer.wait(stop)? {
            return Ok(());
        }
        let first = peer.log().boundary();
        ensure!(
            self.until.is_none_or(|end| first < end),
            "Joined at or past the requested stop"
        );
        record.joined = Some(first);
        observer.ready(peer.log());
        let start = Instant::now();
        while !peer.log().done() && !peer.paused() && self.until != Some(peer.log().boundary()) {
            let tick = peer.log().boundary();
            if !self.fast && matches!(peer, Peer::Host(_)) {
                let due = Duration::from_nanos(u64::from(tick - first) * 1_000_000_000 / 60);
                thread::sleep(due.saturating_sub(start.elapsed()));
            }
            if stop.stopped() {
                break;
            }
            let stage = peer.log().game().state().stage;
            let input = if self.expedition || stage == Stage::Encounter {
                match &self.mode {
                    Mode::Guide => None,
                    Mode::Plan(plan) => plan.input(tick),
                    Mode::Live | Mode::Smoke => observer
                        .command(tick, stage)
                        .map(|input| branch::steer(peer.log().game(), self.seat(), input))
                        .transpose()?,
                }
            } else {
                None
            };
            let turn = match peer.advance(input, (!self.headless()).then_some(&stop.stopped)) {
                Ok(turn) => turn,
                Err(_) if stop.stopped() || peer.paused() => break,
                Err(e) => return Err(e.into()),
            };
            if let Some(command) = input {
                // A buffered guest verifies the command queued for this tick
                // in Guest::exchange. The current sample targets a later turn.
                if !matches!(self.role, Role::Buffered { .. }) {
                    ensure!(turn.commands[self.seat()] == command, "Lost local command");
                }
                record.submitted += 1;
            }
            record.players = turn.players;
            observer.committed(peer.log(), turn);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Record {
    joined: Option<u32>,
    submitted: u32,
    players: u8,
}

enum Peer {
    Host(Host),
    Join(Guest),
}
impl Peer {
    fn open(log: Log, role: Role) -> Result<Self> {
        Ok(match role {
            Role::Host { port, seats } => Self::Host(Host::bind(log, port, seats, true)?),
            Role::Join { port, slot } => Self::Join(Guest::connect(log, port, slot)?),
            Role::Buffered { port, slot } => Self::Join(Guest::connect_buffered(log, port, slot)?),
        })
    }
    fn paused(&self) -> bool {
        matches!(self, Self::Join(guest) if guest.paused())
    }
    fn wait(&mut self, stop: &Cancel) -> Result<bool> {
        if let Self::Host(host) = self {
            writeln!(
                io::stderr().lock(),
                "{}",
                json!({"event":"listening","version":1,
                    "port":host.port()?,"boundary":host.log().boundary()})
            )?;
            let lobby = Instant::now();
            while !host.ready() {
                if stop.stopped() {
                    return Ok(false);
                }
                match host.wait(Duration::from_millis(50)) {
                    Ok(()) => break,
                    Err(e)
                        if e.kind() == io::ErrorKind::TimedOut
                            && lobby.elapsed() < LOBBY_BUDGET =>
                    {
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(!stop.stopped())
    }
    fn log(&self) -> &Log {
        match self {
            Self::Host(p) => p.log(),
            Self::Join(p) => p.log(),
        }
    }
    fn traffic(&self) -> Traffic {
        match self {
            Self::Host(p) => p.traffic(),
            Self::Join(p) => p.traffic(),
        }
    }
    fn advance(&mut self, command: Option<Input>, stop: Option<&AtomicBool>) -> io::Result<Turn> {
        match self {
            Self::Host(p) => p.advance(command),
            Self::Join(p) => match stop {
                Some(cancel) => p.advance_cancellable(command, cancel),
                None => p.advance(command),
            },
        }
    }
}
#[cfg(test)]
mod tests;
