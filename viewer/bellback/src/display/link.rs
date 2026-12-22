//! Keep window input and committed history separate from the network deadlines.
use super::{Playback, keys::Keys};
use crate::{
    hud,
    party::{Cancel, Job, Observer},
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    thread,
};
use taktvale_action::frontier::{
    Input, Save, Stage,
    crew::{Log, Placement, Turn},
};
use winit::{event_loop::EventLoopProxy, keyboard::KeyCode};

pub(super) enum Notice {
    Sync(Box<Save>, Option<Placement>),
    Row {
        boundary: u32,
        turn: Turn,
        expected: Option<[u8; 32]>,
    },
    End(bool),
}

#[derive(Default)]
struct Drive {
    keys: Keys,
    angle: f32,
    guide: bool,
    once: bool,
}
impl Drive {
    fn next(&mut self, stage: Stage) -> Option<Input> {
        if self.guide {
            return None;
        }
        let input = self.keys.command(self.angle, stage);
        if self.once {
            self.guide = true;
        }
        Some(input)
    }
}

struct Feed {
    events: EventLoopProxy<Notice>,
    drive: Arc<Mutex<Drive>>,
}
impl Observer for Feed {
    fn ready(&mut self, log: &Log) {
        let _ = self
            .events
            .send_event(Notice::Sync(Box::new(log.save()), log.placement()));
    }
    fn command(&mut self, _tick: u32, stage: Stage) -> Option<Input> {
        self.drive.lock().unwrap().next(stage)
    }
    fn committed(&mut self, log: &Log, turn: Turn) {
        let _ = self.events.send_event(Notice::Row {
            boundary: log.boundary(),
            turn,
            expected: log.checkpoint().then(|| log.stamp()),
        });
    }
}

pub(super) struct Link {
    pending: Option<(Job, EventLoopProxy<Notice>)>,
    handle: Option<thread::JoinHandle<Result<Value>>>,
    cancel: Arc<Cancel>,
    drive: Arc<Mutex<Drive>>,
    ready: bool,
    players: u8,
    pub ended: bool,
}
impl Link {
    pub fn new(job: Job, events: EventLoopProxy<Notice>) -> Self {
        Self {
            pending: Some((job, events)),
            handle: None,
            cancel: Arc::default(),
            drive: Arc::default(),
            ready: false,
            players: 0,
            ended: false,
        }
    }

    pub fn start(&mut self, angle: f32) -> Result<()> {
        let Some((job, events)) = self.pending.take() else {
            return Ok(());
        };
        self.orbit(angle);
        if job.smoke() {
            let key = if job.departure() {
                KeyCode::KeyW
            } else {
                KeyCode::ShiftLeft
            };
            self.key(key, true);
            self.key(key, false);
            self.drive.lock().unwrap().once = true;
        }
        let cancel = Arc::clone(&self.cancel);
        let mut sink = Feed {
            drive: Arc::clone(&self.drive),
            events,
        };
        self.handle = Some(
            thread::Builder::new()
                .name("bellback-session".into())
                .spawn(move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        job.run(&cancel, &mut sink)
                    }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Party worker panicked")));
                    let _ = sink.events.send_event(Notice::End(result.is_ok()));
                    result
                })?,
        );
        Ok(())
    }
    pub fn close(&mut self) -> Result<Value> {
        self.cancel.request();
        self.handle
            .take()
            .context("Party did not open")?
            .join()
            .map_err(|_| anyhow::anyhow!("Party worker stopped"))?
    }
    pub fn status(&self) -> hud::Party {
        hud::Party {
            players: self.players,
            guide: self.drive.lock().unwrap().guide,
            waiting: !self.ready,
            ended: self.ended,
        }
    }
    pub fn update(&mut self, notice: Notice, tape: &mut Playback) -> Result<bool> {
        match notice {
            Notice::Sync(prefix, placement) => {
                ensure!(
                    !self.ready && tape.placement == placement && tape.boundary() <= prefix.tick,
                    "Unexpected party prefix"
                );
                while tape.boundary() < prefix.tick {
                    tape.advance(prefix.at(tape.boundary()).map_err(anyhow::Error::msg)?)?;
                }
                ensure!(
                    tape.trip.save() == *prefix,
                    "Diverged while joining the party"
                );
                self.ready = true;
            }
            Notice::Row {
                boundary,
                turn,
                expected,
            } => {
                ensure!(
                    self.ready && tape.boundary() + 1 == boundary,
                    "Skipped party tick"
                );
                tape.advance(turn.commands)?;
                if let Some(expected) = expected {
                    ensure!(tape.stamp() == expected, "Local presentation diverged");
                }
                self.players = turn.players;
            }
            Notice::End(success) => {
                self.ended = true;
                if !success {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    pub fn key(&self, key: KeyCode, pressed: bool) {
        let mut d = self.drive.lock().unwrap();
        if key == KeyCode::KeyG && pressed {
            d.guide = !d.guide;
            d.keys = Keys::default();
        } else if !d.guide {
            d.keys.handle(key, pressed);
        }
    }
    pub fn release(&self) {
        self.drive.lock().unwrap().keys = Keys::default();
    }
    pub fn orbit(&self, angle: f32) {
        self.drive.lock().unwrap().angle = angle;
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        if self.handle.is_some() {
            let _ = self.close();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_client_sends_one_real_tap_then_uses_the_guide() {
        let mut d = Drive {
            once: true,
            ..Drive::default()
        };
        d.keys.handle(KeyCode::ShiftLeft, true);
        d.keys.handle(KeyCode::ShiftLeft, false);
        assert_eq!(
            d.next(Stage::Encounter).unwrap().button,
            taktvale_action::frontier::Button::Dodge
        );
        assert_eq!(d.next(Stage::Encounter), None);
    }
}
