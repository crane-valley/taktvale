use super::LinkState;
use anyhow::{Result, ensure};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use taktvale_action::{
    hunt::{Button, Command, Orders, Script},
    party::{Client, Host, LOBBY_BUDGET, Timeline},
};

#[derive(Clone, Copy)]
pub enum Role {
    Host { port: u16, seats: u8 },
    Guest { port: u16, slot: u8 },
}

struct Drive {
    held: Command,
    pressed: Button,
    closed: bool,
}
impl Drive {
    fn next(&mut self) -> Option<Command> {
        if self.closed {
            return None;
        }
        let mut input = self.held;
        if self.pressed != Button::Wait {
            input.button = std::mem::take(&mut self.pressed);
        }
        Some(input)
    }
}
pub enum Message {
    State(LinkState),
    Turn(u32, Orders),
    Check(u32, [u8; 32]),
    Failure(String),
}
pub struct Net {
    drive: Arc<Mutex<Drive>>,
    rx: Receiver<Message>,
}
impl Net {
    pub fn start(spec: Script, role: Role, scripted: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let drive = Arc::new(Mutex::new(Drive {
            held: Command::default(),
            pressed: Button::Wait,
            closed: false,
        }));
        let input = Arc::clone(&drive);
        thread::spawn(move || {
            let result = follow(spec, role, scripted, &input, &tx);
            if let Err(e) = result {
                let _ = tx.send(Message::Failure(e.to_string()));
            }
        });
        Self { drive, rx }
    }
    pub fn input(&self, held: Command, pressed: Button) {
        let mut d = self.drive.lock().unwrap();
        d.held = held;
        if pressed != Button::Wait {
            d.pressed = pressed;
        }
    }
    pub fn blur(&self) {
        let mut d = self.drive.lock().unwrap();
        d.held = Command::default();
        d.pressed = Button::Wait;
    }
    pub fn receive(&self) -> Result<Option<Message>> {
        match self.rx.try_recv() {
            Ok(m) => Ok(Some(m)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => {
                anyhow::bail!("Party worker stopped before its final check")
            }
        }
    }
}
impl Drop for Net {
    fn drop(&mut self) {
        self.drive.lock().unwrap().closed = true
    }
}

fn relay(t: &Timeline, from: u32, tx: &Sender<Message>) -> Result<()> {
    for tick in from..t.boundary() {
        tx.send(Message::Turn(tick, t.orders(tick)?))?;
    }
    if t.complete() || t.boundary().is_multiple_of(60) || from + 1 != t.boundary() {
        tx.send(Message::Check(t.boundary(), t.fingerprint()))?;
    }
    Ok(())
}

fn follow(
    spec: Script,
    role: Role,
    scripted: bool,
    drive: &Mutex<Drive>,
    tx: &Sender<Message>,
) -> Result<()> {
    let timeline = Timeline::new(spec)?;
    match role {
        Role::Host { port, seats } => {
            ensure!(
                (2..=4).contains(&seats) && port > 0,
                "Expected a port and 2 to 4 players"
            );
            let mask = ((1u8 << seats) - 1) & !1;
            let mut h = Host::bind(timeline, port, mask, false)?;
            let pending = Instant::now();
            loop {
                if drive.lock().unwrap().closed {
                    return Ok(());
                }
                match h.wait_for_players(Duration::from_millis(120)) {
                    Ok(()) => break,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::TimedOut
                            && pending.elapsed() < LOBBY_BUDGET =>
                    {
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            tx.send(Message::State(LinkState::Host))?;
            let now = Instant::now();
            while !h.timeline().complete() {
                let t = h.timeline().boundary();
                let when = Duration::from_nanos(u64::from(t) * 1_000_000_000 / 60);
                thread::sleep(when.saturating_sub(now.elapsed()));
                let Some(input) = drive.lock().unwrap().next() else {
                    return Ok(());
                };
                h.advance((!scripted).then_some(input))?;
                relay(h.timeline(), t, tx)?;
            }
        }
        Role::Guest { port, slot } => {
            let mut c = Client::connect(timeline, port, slot)?;
            tx.send(Message::State(LinkState::Guest))?;
            relay(c.timeline(), 0, tx)?;
            while !c.timeline().complete() {
                let t = c.timeline().boundary();
                let Some(input) = drive.lock().unwrap().next() else {
                    return Ok(());
                };
                c.advance((!scripted).then_some(input))?;
                relay(c.timeline(), t, tx)?;
            }
        }
    }
    tx.send(Message::State(LinkState::Finished))?;
    Ok(())
}
