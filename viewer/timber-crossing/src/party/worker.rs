use super::{Endpoint, Room};
use crate::{Launch, controls::Input, session::Source};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use taktvale_action::crossing::{
    Action, Host, Live,
    lobby::{Lobby, Party},
};

#[derive(Debug, Clone, Copy)]
pub enum Notice {
    Listening(u16),
    Connected(u32),
    Accepted(u32, [Action; 4]),
    #[cfg(all(windows, target_arch = "x86_64"))]
    Stopped(bool),
}

struct Keys {
    input: Input,
    guide: bool,
}

pub struct Controls {
    keys: Mutex<Keys>,
    pub cancel: AtomicBool,
}
impl Controls {
    pub fn new(room: &Room) -> Self {
        let mut input = Input::default();
        input.select(Some(room.endpoint.seat()));
        Self {
            keys: Mutex::new(Keys {
                input,
                guide: room.guide,
            }),
            cancel: AtomicBool::new(false),
        }
    }
    fn keys(&self) -> std::sync::MutexGuard<'_, Keys> {
        self.keys.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn key(&self, action: Action, down: bool) {
        self.keys().input.key(action, down);
    }
    pub fn release(&self) {
        let mut keys = self.keys();
        let seat = keys.input.seat;
        keys.input.select(seat);
    }
    pub fn toggle(&self) -> bool {
        let mut keys = self.keys();
        keys.guide = !keys.guide;
        keys.guide
    }
    fn next(&self) -> Option<Action> {
        let mut keys = self.keys();
        keys.input
            .command()
            .or_else(|| (!keys.guide).then_some(Action::Wait))
    }
}

pub struct Outcome {
    pub status: Result<()>,
    pub report: Value,
    pub take: Value,
}

fn open<'a>(
    config: &'a Launch,
    room: &Room,
    control: &Controls,
    send: &impl Fn(Notice),
) -> Result<Party<'a>> {
    let live = match &config.source {
        Source::Recording(take) => take.resume()?,
        Source::Plan(mission) => {
            let mut live = Live::new(mission)?;
            live.guide_to(config.start)?;
            live
        }
    };
    ensure!(
        live.tick() == config.start,
        "Party prefix does not match the view"
    );
    let timeout = Duration::from_secs(30);
    Ok(match &room.endpoint {
        Endpoint::Host { port, guests } => {
            let end = room.stop.unwrap_or_else(|| live.end());
            let lobby = Lobby::bind(*port, Host::Player, guests, live, end)?;
            let port = lobby.port();
            {
                let mut out = io::stdout().lock();
                writeln!(
                    out,
                    "{}",
                    json!({"version":1,"event":"listening","port":port})
                )?;
                out.flush()?;
            }
            send(Notice::Listening(port));
            lobby.accept(timeout, &control.cancel)?
        }
        Endpoint::Join { port, seat } => Party::join(*port, *seat, live, timeout, &control.cancel)?,
    })
}

pub fn run(
    config: &Launch,
    room: &Room,
    control: &Controls,
    send: impl Fn(Notice),
) -> Result<Outcome> {
    let mut party = open(config, room, control, &send)?;
    send(Notice::Connected(party.end()));
    let interval =
        Duration::from_nanos(1_000_000_000_u64.div_ceil(config.scene.turns_per_second.into()));
    let pacing = matches!(room.endpoint, Endpoint::Host { .. });
    let status = (|| -> Result<()> {
        let mut next = Instant::now();
        while party.tick() < party.end() {
            // Guest receipt and host pacing stay independent of paint events.
            if pacing {
                while !control.cancel.load(Ordering::Relaxed) {
                    let wait = next.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        break;
                    }
                    thread::park_timeout(wait);
                }
                next = Instant::now() + interval;
            }
            if control.cancel.load(Ordering::Relaxed) {
                break;
            }
            let before = party.tick();
            let row = party.step(control.next())?;
            send(Notice::Accepted(before, row));
        }
        Ok(())
    })();
    Ok(Outcome {
        status,
        report: party.report()?,
        take: party.capture()?,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mode, session::Session};
    use std::sync::mpsc;

    fn launch(text: &str) -> Launch {
        Launch::parse(
            &text
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    #[test]
    fn assist_and_focus_changes_clear_held_actions() {
        let app = launch("join 6107 4 --guide --hearth");
        let room = app.party.as_ref().unwrap();
        assert_eq!(room.endpoint.seat(), 4);
        let keys = Controls::new(room);
        assert_eq!(keys.next(), None);
        keys.key(Action::West, true);
        keys.key(Action::Tend, true);
        assert_eq!(keys.next(), Some(Action::Tend));
        keys.key(Action::Haul, true);
        assert_eq!(keys.next(), Some(Action::Haul));
        assert_eq!(keys.next(), Some(Action::West));
        keys.release();
        assert_eq!(keys.next(), None);
        assert!(!keys.toggle());
        assert_eq!(keys.next(), Some(Action::Wait));
        keys.key(Action::East, true);
        keys.release();
        assert_eq!(keys.next(), Some(Action::Wait));
    }

    #[test]
    fn history_reaches_the_display_even_when_it_does_not_redraw() -> Result<()> {
        let host = launch("host 0 4 --guide --hearth --start 96 --stop 102 --smoke");
        assert_eq!(host.mode, Mode::Smoke);
        assert_eq!(host.seat, Some(1));
        let (tx, rx) = mpsc::channel();
        let (hosted, joined) = thread::scope(|scope| -> Result<_> {
            let room = host.party.as_ref().unwrap();
            let config = &host;
            let worker = scope.spawn(move || {
                run(config, room, &Controls::new(room), |n| {
                    tx.send(n).unwrap();
                })
            });
            let Notice::Listening(port) = rx.recv_timeout(Duration::from_secs(4))? else {
                anyhow::bail!("Expected a listening port")
            };
            let client = launch(&format!("join {port} 4 --hearth --start 96 --smoke"));
            let peer = client.party.as_ref().unwrap();
            let joined = run(&client, peer, &Controls::new(peer), |_| {})?;
            Ok((worker.join().unwrap()?, joined))
        })?;
        hosted.status?;
        joined.status?;
        assert_eq!(hosted.take, joined.take);
        let mut game = Session::open(&host.source, host.start, false, Host::Offline)?;
        let Notice::Connected(stop) = rx.recv()? else {
            anyhow::bail!("Expected a start")
        };
        game.end = stop;
        for note in rx {
            let Notice::Accepted(tick, row) = note else {
                anyhow::bail!("Unexpected event")
            };
            assert_eq!(tick, game.tick());
            assert_eq!(row[3], Action::Wait);
            game.apply(row)?;
        }
        assert_eq!(game.tick(), 102);
        assert!(game.done());
        assert_eq!(hosted.report["replay"], game.report()?["replay"]);
        assert_eq!(game.take()?, hosted.take);
        Ok(())
    }
}
