use std::time::{Duration, Instant};
use taktvale_action::crossing::Action;

#[derive(Default)]
pub struct Clock {
    last: Option<Instant>,
    fraction: u64,
}

impl Clock {
    pub fn reset(&mut self) {
        self.last = None;
    }
    pub fn turns(&mut self, now: Instant, rate: u16) -> u32 {
        let Some(previous) = self.last.replace(now) else {
            return 0;
        };
        // Ignore the long gap of a debugger stop. A slow display still
        // executes every accepted turn in order, up to 1.25 s for even the lowest FPS cap.
        let dt = now
            .saturating_duration_since(previous)
            .min(Duration::from_millis(1250));
        self.fraction += dt.as_nanos() as u64 * u64::from(rate);
        let turns = self.fraction / 1_000_000_000;
        self.fraction %= 1_000_000_000;
        turns as u32
    }
}

#[derive(Default)]
pub struct Input {
    held: Vec<Action>,
    tap: Option<Action>,
    command: Option<Action>,
    pub seat: Option<u8>,
}

impl Input {
    pub fn select(&mut self, seat: Option<u8>) {
        *self = Self {
            seat,
            ..Self::default()
        };
    }
    pub fn key(&mut self, action: Action, pressed: bool) {
        if self.seat.is_none() {
            return;
        }
        if matches!(action, Action::Build | Action::Fell | Action::Tend) {
            if pressed {
                self.command = Some(action);
            }
        } else {
            self.held.retain(|&a| a != action);
            if pressed {
                self.held.push(action);
                self.tap = Some(action);
            }
        }
    }
    pub fn next(&mut self) -> Option<(u8, Action)> {
        let seat = self.seat?;
        Some((seat, self.command().unwrap_or(Action::Wait)))
    }

    pub fn command(&mut self) -> Option<Action> {
        self.command
            .take()
            .or_else(|| self.tap.take())
            .or_else(|| self.held.last().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    #[test]
    fn commands_are_single_turn_and_seat_local() {
        let mut input = Input::default();
        input.key(Build, true);
        assert_eq!(input.next(), None);
        input.select(Some(2));
        input.key(West, true);
        input.key(West, false);
        assert_eq!(input.next(), Some((2, West)));
        assert_eq!(input.next(), Some((2, Wait)));
        input.key(North, true);
        input.key(Fell, true);
        input.key(Fell, false);
        assert_eq!(input.next(), Some((2, Fell)));
        assert_eq!(input.next(), Some((2, North)));
        input.key(East, true);
        assert_eq!(input.next(), Some((2, East)));
        input.key(East, false);
        assert_eq!(input.next(), Some((2, North)));
        input.key(Tend, true);
        assert_eq!(input.next(), Some((2, Tend)));
        assert_eq!(input.next(), Some((2, North)));
        input.key(Build, true);
        input.select(Some(3));
        assert_eq!(input.next(), Some((3, Wait)));
        input.select(None);
        assert_eq!(input.next(), None);
    }

    #[test]
    fn rates_carry_fraction_across_frames_and_drop_idle_time() {
        let start = Instant::now();
        for frames in [10, 30, 60, 120] {
            let mut c = Clock::default();
            let mut count = 0;
            for i in 0..=frames {
                count += c.turns(start + Duration::from_nanos(i * 1_000_000_000 / frames), 15);
            }
            assert_eq!(count, 15);
            c.reset();
            assert_eq!(c.turns(start + Duration::from_secs(100), 15), 0);
            assert_eq!(c.turns(start + Duration::from_secs(200), 15), 18);
            assert_eq!(c.turns(start + Duration::from_millis(200020), 15), 1);
        }
    }
}
