use super::{Menu, Text, preferences::Preferences};
use std::time::{Duration, Instant};
use taktvale_windows::player::{
    Controllers,
    pad::{
        Button::{self, *},
        Family, State,
    },
};
use winit::{
    event_loop::ControlFlow,
    keyboard::KeyCode::{self, *},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    South,
    East,
    West,
    North,
    LB,
    RB,
    RT,
    LS,
    RS,
    View,
    Up,
    Right,
    Down,
    Left,
    LayerSouth,
    LayerEast,
    LayerWest,
    LayerNorth,
}

// Stable profile order. Menu, the modifier, movement and camera cannot be displaced.
pub(super) const SLOTS: [(Slot, Button, bool); 18] = [
    (Slot::South, South, false),
    (Slot::East, East, false),
    (Slot::West, West, false),
    (Slot::North, North, false),
    (Slot::LB, LeftBumper, false),
    (Slot::RB, RightBumper, false),
    (Slot::RT, RightTrigger, false),
    (Slot::LS, LeftStick, false),
    (Slot::RS, RightStick, false),
    (Slot::View, View, false),
    (Slot::Up, Up, false),
    (Slot::Right, Right, false),
    (Slot::Down, Down, false),
    (Slot::Left, Left, false),
    (Slot::LayerSouth, South, true),
    (Slot::LayerEast, East, true),
    (Slot::LayerWest, West, true),
    (Slot::LayerNorth, North, true),
];

impl Slot {
    pub fn index(self) -> Option<usize> {
        SLOTS.iter().position(|s| s.0 == self)
    }
    pub(super) fn binding(self, p: &Preferences) -> Option<(Button, bool)> {
        let (_, button, layer) = SLOTS[p.pad[self.index()?] as usize];
        Some((button, layer))
    }
    pub(super) fn label(self, p: &Preferences, family: Family) -> Option<&'static str> {
        let (button, layer) = self.binding(p)?;
        if !layer {
            return Some(button.label(family));
        }
        Some(match (family, button) {
            (Family::Xbox, South) => "LT + A",
            (Family::Xbox, East) => "LT + B",
            (Family::Xbox, West) => "LT + X",
            (Family::Xbox, _) => "LT + Y",
            (_, South) => "L2 + Cross",
            (_, East) => "L2 + Circle",
            (_, West) => "L2 + Square",
            (_, _) => "L2 + Triangle",
        })
    }
}

#[derive(Default)]
pub(super) struct Pad {
    pub reader: Option<Controllers>,
    pub family: Option<Family>,
    pub last_pad: bool,
    last: State,
    waiting: bool,
    latched: Vec<(Button, KeyCode)>,
    movement: [bool; 4],
    modifier: bool,
    last_time: Option<Instant>,
    next: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Update {
    pub keys: Vec<(KeyCode, bool)>,
    pub look: [f32; 2],
    pub zoom: f32,
    pub clear: bool,
    pub redraw: bool,
}

impl Pad {
    fn forget(&mut self) {
        self.last = State::default();
        self.latched.clear();
        self.movement = [false; 4];
        self.modifier = false;
        self.last_time = None;
        self.waiting = true;
    }
    pub fn reset(&mut self) {
        self.forget();
        if let Some(c) = &mut self.reader {
            c.reset();
        }
        // A paused player may have no future redraw to wake the pad.
        self.next = self.reader.as_ref().map(|_| Instant::now());
    }
    pub fn holds(&self, key: KeyCode) -> bool {
        [KeyW, KeyS, KeyA, KeyD]
            .iter()
            .position(|&k| k == key)
            .is_some_and(|i| self.movement[i])
            || self.latched.iter().any(|&(_, k)| k == key)
    }
}

impl Menu {
    pub fn poll(&mut self, now: Instant, board: bool) -> Update {
        if self.pad.next.is_some_and(|next| next > now) {
            return Update::default();
        }
        let Some(reader) = &mut self.pad.reader else {
            return Update::default();
        };
        let (family, state) = reader.sample(now, self.profile.preferences.controller.source());
        self.pad.next = Some(now + Duration::from_millis(if family.is_some() { 8 } else { 150 }));
        self.process(family, state, now, board)
    }

    pub fn deadline(&self, policy: ControlFlow) -> ControlFlow {
        let Some(next) = self.pad.next else {
            return policy;
        };
        Self::wake_by(policy, next)
    }

    pub fn wake_by(policy: ControlFlow, next: Instant) -> ControlFlow {
        match policy {
            ControlFlow::Poll => policy,
            ControlFlow::Wait => ControlFlow::WaitUntil(next),
            ControlFlow::WaitUntil(time) => ControlFlow::WaitUntil(time.min(next)),
        }
    }

    pub(crate) fn process(
        &mut self,
        family: Option<Family>,
        state: State,
        now: Instant,
        board: bool,
    ) -> Update {
        let mut out = Update::default();
        if self.pad.family != family {
            self.pad.family = family;
            out.redraw = true;
            if state.neutral() {
                self.pad.modifier = false;
                self.pad.last_pad = false;
            }
            if self.capture == Some(super::Capture::Pad) {
                self.capture = None;
                self.status = Text::Live;
                self.pad.waiting = true;
            }
        }
        let state = if self.pad.waiting {
            self.pad.waiting = !state.neutral();
            State::default()
        } else {
            state
        };
        let old = std::mem::replace(&mut self.pad.last, state);
        let elapsed = self.pad.last_time.replace(now).map_or(0., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        let pressed = |b| state.held(b) && !old.held(b);
        if !state.neutral() && old != state {
            self.pad.last_pad = true;
            out.redraw = true;
        }
        if pressed(Button::Menu) {
            self.toggle();
            out.clear = true;
            out.redraw = true;
            return out;
        }
        if state.held(LeftTrigger) != old.held(LeftTrigger) {
            self.pad.modifier = self
                .profile
                .preferences
                .modifier(self.pad.modifier, state.held(LeftTrigger));
        }
        if self.open {
            if self.capture == Some(super::Capture::Pad) {
                if let Some(button) = Button::ALL
                    .into_iter()
                    .find(|&b| b != LeftTrigger && pressed(b))
                    && let Some(from) = self.actions[self.row - 1].2.index()
                    && let Some(to) = slot_for(button, self.pad.modifier)
                {
                    let slots = &mut self.profile.preferences.pad;
                    if let Some(other) = slots.iter().position(|&s| s == to as u8) {
                        slots.swap(from, other);
                        self.capture = None;
                        self.status = Text::Edited;
                        self.pad.forget();
                    }
                }
                return out;
            }
            let [x, y] = state.left;
            let [a, b] = old.left;
            let key = if pressed(East) {
                Escape
            } else if pressed(RightStick) {
                F1
            } else if pressed(RightBumper) || pressed(LeftBumper) {
                Tab
            } else if pressed(North) {
                KeyS
            } else if pressed(West) {
                Delete
            } else if pressed(South) {
                Enter
            } else if pressed(Up) || y > 0.55 && b <= 0.55 {
                ArrowUp
            } else if pressed(Down) || y < -0.55 && b >= -0.55 {
                ArrowDown
            } else if pressed(Left) || x < -0.55 && a >= -0.55 {
                ArrowLeft
            } else if pressed(Right) || x > 0.55 && a <= 0.55 {
                ArrowRight
            } else {
                return out;
            };
            if self.capture.is_none() || key == Escape {
                self.command(key, super::Capture::Pad);
                out.clear = !self.open;
                out.redraw = true;
            }
            return out;
        }
        if board {
            for (button, key) in [
                (Left, ArrowLeft),
                (Right, ArrowRight),
                (South, Enter),
                (North, KeyG),
            ] {
                if pressed(button) {
                    out.keys.push((key, true));
                    break;
                }
            }
            return out;
        }

        let keyboard = &self.held;
        self.pad.latched.retain(|&(b, k)| {
            if state.held(b) {
                return true;
            }
            if !keyboard.contains(&k) {
                out.keys.push((k, false))
            }
            false
        });
        let [x, y] = state.left;
        for ((key, amount), held) in [(KeyW, y), (KeyS, -y), (KeyA, -x), (KeyD, x)]
            .into_iter()
            .zip(&mut self.pad.movement)
        {
            let active = amount > if *held { 0.20 } else { 0.35 };
            if *held != active && !keyboard.contains(&key) {
                out.keys.push((key, active))
            }
            *held = active;
        }
        let p = &self.profile.preferences;
        for button in Button::ALL.into_iter().filter(|&b| pressed(b)) {
            let shifted = self.pad.modifier;
            if shifted && matches!(button, LeftBumper | RightBumper) {
                out.zoom = if button == RightBumper { 1. } else { -1. };
                continue;
            }
            let key = shortcut(button, shifted).or_else(|| {
                let slot = slot_for(button, shifted)?;
                self.actions
                    .iter()
                    .find(|a| a.2.index().is_some_and(|i| p.pad[i] == slot as u8))
                    .map(|a| a.0)
            });
            if let Some(k) = key {
                self.pad.latched.push((button, k));
                if !keyboard.contains(&k) {
                    out.keys.push((k, true))
                }
            }
        }
        out.look = state.right.map(|v| v * elapsed * self.sensitivity());
        out
    }
}

// Only the player decides whether a seat or replay command is available.
fn shortcut(button: Button, shift: bool) -> Option<KeyCode> {
    if !shift {
        return None;
    }
    match button {
        Up => Some(Digit1),
        Right => Some(Digit2),
        Down => Some(Digit3),
        Left => Some(Digit4),
        LeftStick => Some(ArrowLeft),
        RightStick => Some(ArrowRight),
        RightTrigger => Some(Period),
        _ => None,
    }
}

fn slot_for(button: Button, shift: bool) -> Option<usize> {
    let layer = shift && matches!(button, South | East | West | North);
    if shortcut(button, shift).is_some() || shift && matches!(button, LeftBumper | RightBumper) {
        return None;
    }
    SLOTS
        .iter()
        .position(|&(_, b, l)| b == button && l == layer)
}
