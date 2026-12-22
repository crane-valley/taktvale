use taktvale_action::crossing::Action;

#[path = "../../src/expedition/shell/ticks.rs"]
mod ticks;
#[cfg(all(windows, target_arch = "x86_64"))]
pub use ticks::Clock;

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
        if action.one_shot() {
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
}
