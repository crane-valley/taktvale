use crate::{
    audio,
    model::{Action, Mode, Session, View},
};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use winit::keyboard::KeyCode;

pub fn bit(code: KeyCode) -> u8 {
    use KeyCode::*;
    match code {
        KeyA => 1,
        KeyD => 2,
        KeyW => 4,
        KeyS => 8,
        ArrowLeft => 16,
        ArrowRight => 32,
        ArrowUp => 64,
        ArrowDown => 128,
        _ => 0,
    }
}
pub fn command(code: KeyCode, keys: u8) -> Option<Action> {
    use KeyCode::*;
    Some(match code {
        Space => Action::Toggle,
        KeyN => Action::Step(keys),
        BracketLeft => Action::Select(-1),
        BracketRight => Action::Select(1),
        KeyX => Action::Edit(keys),
        Enter => Action::Confirm,
        KeyR => Action::Replay,
        KeyF => Action::Example,
        Backspace => Action::Reset,
        KeyY => Action::Retry,
        KeyU => Action::Discard,
        _ => return None,
    })
}

pub struct Controls {
    pub keys: AtomicU8,
    pub sound: AtomicBool,
    view: Mutex<View>,
    busy: Mutex<Option<Instant>>,
    focus: AtomicBool,
}
pub struct Player {
    pub state: Arc<Controls>,
    tx: SyncSender<Action>,
}
impl Player {
    pub fn spawn(path: &Path, smoke: bool) -> Self {
        let mut sim = Session::new(path, false);
        if smoke {
            sim.act(Action::Toggle).unwrap();
        }
        let state = Arc::new(Controls {
            keys: AtomicU8::new(0),
            sound: AtomicBool::new(!smoke),
            view: Mutex::new(sim.view()),
            busy: Mutex::new(None),
            focus: AtomicBool::new(true),
        });
        let ctrl = state.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let audio = audio::output();
            let mut next = Instant::now();
            let mut ticks = 0;
            loop {
                let playing = sim.mode() != Mode::Paused;
                let wait = if playing {
                    next.saturating_duration_since(Instant::now())
                } else {
                    Duration::from_secs(60)
                };
                let action = match rx.recv_timeout(wait) {
                    Ok(cmd) => cmd,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(_) if !playing => continue,
                    Err(_) => {
                        let mut busy = ctrl.busy.lock().unwrap();
                        if busy.is_some() {
                            continue;
                        }
                        *busy = Some(Instant::now());
                        let held = if smoke {
                            [0x99, 0x55, 0x66, 0xaa][ticks % 4]
                        } else {
                            ctrl.keys.load(Ordering::Relaxed)
                        };
                        ticks += 1;
                        if !smoke && !ctrl.focus.load(Ordering::Relaxed) {
                            Action::Toggle
                        } else {
                            Action::Tick(held)
                        }
                    }
                };
                match sim.act(action) {
                    Ok(events) => {
                        if ctrl.sound.load(Ordering::Relaxed) {
                            for event in events {
                                let _ = audio.try_send(event);
                            }
                        }
                    }
                    Err(err) => eprintln!("Session paused: {err}"),
                }
                if matches!(action, Action::Tick(_)) || !playing {
                    let now = Instant::now();
                    if !playing || next + Duration::from_millis(100) < now {
                        next = now;
                    }
                    next += Duration::from_nanos(16_666_667);
                }
                *ctrl.view.lock().unwrap() = sim.view();
                *ctrl.busy.lock().unwrap() = None;
            }
        });
        Self { state, tx }
    }
    pub fn view(&self) -> (View, bool) {
        let busy = self
            .state
            .busy
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() > Duration::from_millis(30));
        (self.state.view.lock().unwrap().clone(), busy)
    }
    pub fn input(&self, key: KeyCode, down: bool, repeat: bool) {
        let state = &self.state;
        if !down {
            state.keys.fetch_and(!bit(key), Ordering::Relaxed);
            return;
        }
        if repeat {
            return;
        }
        let mut busy = state.busy.lock().unwrap();
        if busy.is_some_and(|t| t.elapsed() > Duration::from_millis(30)) {
            return;
        }
        let mask = bit(key);
        state.keys.fetch_or(mask, Ordering::Relaxed);
        if key == KeyCode::KeyM {
            state.sound.fetch_xor(true, Ordering::Relaxed);
        }
        if let Some(cmd) = command(key, state.keys.load(Ordering::Relaxed))
            && busy.is_none()
            && self.tx.try_send(cmd).is_ok()
        {
            *busy = Some(Instant::now());
        }
    }
    pub fn focus(&self, on: bool) {
        self.state.focus.store(on, Ordering::Relaxed);
        if !on {
            self.state.keys.store(0, Ordering::Relaxed);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::KeyCode::*;
    #[test]
    fn player_nibbles() {
        for (i, k) in [
            KeyA, KeyD, KeyW, KeyS, ArrowLeft, ArrowRight, ArrowUp, ArrowDown,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(bit(k), 1 << i);
        }
        assert!(matches!(
            command(KeyX, bit(KeyD) | bit(ArrowLeft)),
            Some(Action::Edit(0x12))
        ));
    }
}
