use super::*;
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::Instant,
};
use taktvale_action::{
    frontier::crew::{Guest, Host, Log, Placement, Recording, Traffic, Turn, stamp},
    party::LOBBY_BUDGET,
};
#[derive(Clone, Copy)]
enum Role {
    Host { port: u16, seats: u8 },
    Join { port: u16, slot: u8 },
}
enum Message {
    Sync(u32, [u8; 32]),
    Turn(u32, Turn),
    End(Traffic),
    Error(String),
}

#[derive(Default)]
struct Drive {
    guided: bool,
    held: Input,
    tap: Button,
    stop: bool,
}
impl Drive {
    fn take(&mut self) -> Option<Input> {
        if self.guided {
            return None;
        }
        let tap = std::mem::take(&mut self.tap);
        let mut c = self.held;
        if tap != Button::Wait {
            c.button = tap;
        }
        Some(c)
    }
}
pub(super) struct Link {
    input: Arc<Mutex<Drive>>,
    messages: Receiver<Message>,
    writer: Option<thread::JoinHandle<()>>,
    pub(super) placement: Option<Placement>,
    pub hosting: bool,
    pub hidden: bool,
    pub players: u8,
    pub joined: bool,
    pub finished: Option<Traffic>,
    pub failure: Option<String>,
}
impl Drop for Link {
    fn drop(&mut self) {
        self.stop_writer();
    }
}
impl Link {
    fn stop_writer(&mut self) {
        self.input.lock().unwrap().stop = true;
        if let Some(worker) = self.writer.take() {
            if worker.join().is_err() {
                self.failure = Some("Host worker panicked".into());
            }
            for msg in self.messages.try_iter() {
                if let Message::Error(message) = msg {
                    self.failure = Some(message);
                }
            }
        }
    }
    fn open(role: Role, log: Log, guide: bool, hidden: bool) -> Self {
        let input = Arc::new(Mutex::new(Drive {
            guided: guide,
            ..Default::default()
        }));
        let (tx, messages) = mpsc::channel();
        let drive = Arc::clone(&input);
        let stored = log.stored();
        let placement = log.placement();
        let worker = thread::spawn(move || match run(role, log, &drive, &tx) {
            Ok(Some(t)) => {
                let _ = tx.send(Message::End(t));
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Message::Error(e.to_string()));
            }
        });
        Self {
            input,
            messages,
            writer: stored.then_some(worker),
            placement,
            hosting: matches!(role, Role::Host { .. }),
            hidden,
            players: 0,
            joined: false,
            finished: None,
            failure: None,
        }
    }
    pub(super) fn reset(&self, guide: bool) {
        let mut d = self.input.lock().unwrap();
        d.guided = guide;
        d.held = Input::default();
        d.tap = Button::Wait;
    }
    fn send(&self, held: Input, tap: Button, guide: bool) {
        let mut d = self.input.lock().unwrap();
        d.guided = guide;
        d.held = held;
        if tap != Button::Wait {
            d.tap = tap;
        }
    }
}
fn announce(log: &Log, tx: &Sender<Message>) -> Result<()> {
    for i in 0..log.boundary() {
        tx.send(Message::Turn(i, log.turn(i)?))?;
    }
    tx.send(Message::Sync(log.boundary(), log.stamp()))?;
    Ok(())
}
fn forward(log: &Log, turn: Turn, tx: &Sender<Message>) -> Result<()> {
    tx.send(Message::Turn(log.boundary() - 1, turn))?;
    if log.checkpoint() {
        tx.send(Message::Sync(log.boundary(), log.stamp()))?;
    }
    Ok(())
}
fn run(
    role: Role,
    log: Log,
    input: &Mutex<Drive>,
    tx: &Sender<Message>,
) -> Result<Option<Traffic>> {
    match role {
        Role::Host { port, seats } => {
            let mut host = Host::bind(log, port, seats, true)?;
            eprintln!(
                "Expedition open on 127.0.0.1:{} for {seats} travelers",
                host.port()?
            );
            let lobby = Instant::now();
            while !host.ready() {
                if input.lock().unwrap().stop {
                    return Ok(None);
                }
                match host.wait(Duration::from_millis(100)) {
                    Ok(()) => break,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::TimedOut
                            && lobby.elapsed() < LOBBY_BUDGET =>
                    {
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            announce(host.log(), tx)?;
            let first = host.log().boundary();
            let start = Instant::now();
            while !host.log().done() {
                let t = host.log().boundary() - first;
                thread::sleep(
                    Duration::from_nanos(u64::from(t) * 1_000_000_000 / 60)
                        .saturating_sub(start.elapsed()),
                );
                let cmd = {
                    let mut d = input.lock().unwrap();
                    if d.stop {
                        return Ok(None);
                    }
                    d.take()
                };
                let turn = host.advance(cmd)?;
                forward(host.log(), turn, tx)?;
            }
            Ok(Some(host.traffic()))
        }
        Role::Join { port, slot } => {
            let mut guest = Guest::connect(log, port, slot)?;
            announce(guest.log(), tx)?;
            while !guest.log().done() {
                let cmd = {
                    let mut d = input.lock().unwrap();
                    if d.stop {
                        return Ok(None);
                    }
                    d.take()
                };
                let turn = guest.advance(cmd)?;
                forward(guest.log(), turn, tx)?;
            }
            Ok(Some(guest.traffic()))
        }
    }
}

impl Trip<'_> {
    pub(super) fn network_step(&mut self) -> Result<()> {
        let held = self.held();
        let tap = std::mem::take(&mut self.button);
        let Some(link) = &self.link else {
            bail!("Missing party link")
        };
        if link.failure.is_some() || link.finished.is_some() {
            return Ok(());
        }
        link.send(held, tap, self.pilot == Pilot::Guide);
        // Drain a bounded slice of the initial journal before the next redraw.
        for _ in 0..2048 {
            match self.link.as_ref().unwrap().messages.try_recv() {
                Ok(Message::Turn(tick, turn)) => {
                    ensure!(tick == self.at(), "Skipped expedition turn");
                    self.advance(turn.commands)?;
                    self.clock = self.at();
                    self.link.as_mut().unwrap().players = turn.players;
                }
                Ok(Message::Sync(t, expected)) => {
                    let actual = self
                        .link
                        .as_ref()
                        .unwrap()
                        .placement
                        .map_or_else(|| stamp(self.game()), |p| p.stamp(self.game()));
                    ensure!(
                        t == self.at() && actual == expected,
                        "Local presentation diverged"
                    );
                    self.link.as_mut().unwrap().joined = true;
                }
                Ok(Message::End(traffic)) => {
                    ensure!(self.game().finished(), "Unexpected expedition end");
                    self.link.as_mut().unwrap().finished = Some(traffic);
                    return Ok(());
                }
                Ok(Message::Error(e)) => {
                    self.link.as_mut().unwrap().failure = Some(e);
                    return Ok(());
                }
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => {
                    bail!("Expedition worker ended without a result")
                }
            }
        }
        Ok(())
    }
}

pub(super) fn launch(args: &[String]) -> Result<()> {
    let [op, port, num, rest @ ..] = args else {
        bail!("Expected host PORT SEATS or join PORT SLOT");
    };
    let port = port.parse::<u16>()?;
    let num = num.parse::<u8>()?;
    ensure!(port > 0, "Choose a nonzero port");
    let (role, slot) = if op == "host" {
        ensure!((2..=4).contains(&num), "Invite two through four players");
        (Role::Host { port, seats: num }, 0)
    } else {
        ensure!(num < 4, "Use a slot from 0 to 3");
        (Role::Join { port, slot: num }, num as usize)
    };
    let (guide, hidden, rest) = match rest {
        [flag, rest @ ..] if flag == "--hidden" => (true, true, rest),
        [flag, rest @ ..] if flag == "--guide" => (true, false, rest),
        _ => (false, false, rest),
    };
    let (out, rest) = match rest {
        [flag, file, rest @ ..] if flag == "--record" => (Some(Path::new(file)), rest),
        _ => (None, rest),
    };
    if let Some(path) = out {
        ensure!(!path.try_exists()?, "Choose a new recording");
    }
    let log = match rest {
        [] => Log::new(mission(&[])?)?,
        [flag, dir] if flag == "--world" && op == "host" => Log::open(Path::new(dir))?,
        [flag, file] if flag == "--mission" => Log::new(mission(std::slice::from_ref(file))?)?,
        [flag, file] if flag == "--resume" => {
            Recording::read(&bounded(Path::new(file), frontier::world::MAX_WORLD_SAVE)?)?
                .restore()?
        }
        _ => bail!(
            "Use [--hidden | --guide] [--record NEW] [--resume SAVE | --mission FILE | --world HOST_DIR]"
        ),
    };
    ensure!(!log.done(), "Expedition ended");
    let m = log.game().mission().clone();
    let mut trip = Trip::new(&m, slot)?;
    trip.pilot = if guide { Pilot::Guide } else { Pilot::Local };
    trip.link = Some(Link::open(role, log, guide, hidden));
    let mut trip = shell::run(trip, false)?;
    trip.link.as_mut().unwrap().stop_writer();
    let link = trip.link.as_ref().unwrap();
    if link.joined {
        trip.store(out)?;
    }
    if let Some(e) = &link.failure {
        bail!("Expedition network failed at {}: {e}", trip.at());
    }
    if hidden {
        ensure!(link.finished.is_some(), "No final receipt");
    }
    println!(
        "{}",
        json!({"version":1,"role":op,"slot":slot,"joined":link.joined,"traffic":link.finished,
        "players":link.players,"run":trip.game().report()})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_survive_redraws_and_clear_on_focus_loss() -> Result<()> {
        let m = mission(&[])?;
        let mut t = Trip::new(&m, 1)?;
        let (_tx, messages) = mpsc::channel();
        let input = Arc::new(Mutex::new(Drive::default()));
        t.link = Some(Link {
            input: input.clone(),
            messages,
            writer: None,
            placement: None,
            hosting: false,
            hidden: false,
            players: 0,
            joined: true,
            finished: None,
            failure: None,
        });
        t.pilot = Pilot::Local;
        t.button(Key::KeyP)?;
        assert!(!t.paused);
        t.controls.keys.insert(Key::KeyW);
        t.button(Key::KeyE)?;
        t.network_step()?;
        t.network_step()?;
        assert_eq!(
            input.lock().unwrap().take(),
            Some(Input {
                x: 1,
                z: 0,
                button: Button::Use
            })
        );
        assert_eq!(
            input.lock().unwrap().take(),
            Some(Input {
                x: 1,
                z: 0,
                button: Button::Wait
            })
        );
        t.primary(true);
        t.network_step()?;
        t.blur();
        assert_eq!(input.lock().unwrap().take(), Some(Input::default()));
        t.button(Key::KeyG)?;
        assert!(input.lock().unwrap().take().is_none());
        t.button(Key::KeyG)?;
        assert_eq!(input.lock().unwrap().take(), Some(Input::default()));
        Ok(())
    }

    #[test]
    fn resumed_guest_projects_only_committed_turns() -> Result<()> {
        project_prefix(None)
    }

    #[test]
    fn placed_guest_keeps_the_host_clock_and_anchor_when_recording() -> Result<()> {
        use taktvale_action::space3::{Position, WorldAnchor, WorldTick};
        project_prefix(Some(Placement {
            anchor: WorldAnchor::new(Position::new([4096000000, -1, -4096000000]).unwrap()),
            first_tick: WorldTick((1_u64 << 53) - 1),
        }))
    }

    fn project_prefix(placement: Option<Placement>) -> Result<()> {
        let mut m = mission(&[])?;
        m.ticks = 1021;
        let mut before = Trip::new(&m, 3)?;
        before.seek(910)?;
        let start = Recording::capture(before.journal, placement)?;
        let mut host = Host::bind(start.restore()?, 0, 2, true)?;
        let mut guest = Trip::new(&m, 1)?;
        guest.pilot = Pilot::Guide;
        guest.link = Some(Link::open(
            Role::Join {
                port: host.port()?,
                slot: 1,
            },
            Recording::capture(Journal::new(m.clone()).map_err(|e| anyhow!(e))?, placement)?
                .restore()?,
            true,
            true,
        ));
        host.wait(Duration::from_secs(6))?;
        assert_eq!(host.traffic().catchup, 910);
        while !host.log().done() {
            let button = if host.log().boundary() == 920 {
                Button::Dodge
            } else {
                Button::Wait
            };
            host.advance(Some(Input {
                x: 0,
                z: -1,
                button,
            }))?;
        }
        let start = Instant::now();
        while !guest.finished_run() {
            guest.update(Duration::ZERO)?;
            assert!(start.elapsed() < Duration::from_secs(6));
            thread::yield_now();
        }
        let link = guest.link.as_ref().unwrap();
        assert!(link.joined && guest.fighting());
        assert_eq!(link.finished.unwrap().receipts, 1);
        assert_eq!(guest.journal.save(), host.log().save());
        let file = std::env::temp_dir().join(format!(
            "taktvale-crew-{}-{}.json",
            std::process::id(),
            host.port()?
        ));
        guest.store(Some(&file))?;
        let bytes = std::fs::read(&file)?;
        std::fs::remove_file(&file)?;
        assert_eq!(bytes, serde_json::to_vec(&host.log().recording()?)?);
        assert_eq!(Recording::read(&bytes)?.restore()?.placement(), placement);
        assert_eq!(
            guest.journal.save().at(920).unwrap()[0].button,
            Button::Dodge
        );
        Ok(())
    }

    #[test]
    fn divergent_local_view_stops_before_any_future_turn() -> Result<()> {
        let m = mission(&[])?;
        let mut t = Trip::new(&m, 0)?;
        let (tx, messages) = mpsc::channel();
        let input = Arc::new(Mutex::new(Drive::default()));
        t.link = Some(Link {
            input,
            messages,
            writer: None,
            placement: None,
            hosting: true,
            hidden: false,
            players: 0,
            joined: false,
            finished: None,
            failure: None,
        });
        tx.send(Message::Sync(0, [0; 32])).unwrap();
        tx.send(Message::Turn(
            0,
            Turn {
                commands: t.game().scripted(),
                players: 3,
            },
        ))
        .unwrap();
        assert!(t.network_step().is_err());
        assert_eq!(t.at(), 0);
        Ok(())
    }
}
