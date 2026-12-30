use crate::{Button, Event, Key, Pointer};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Keys(u128);
const _: () = assert!(Key::ALL.len() <= u128::BITS as usize);

impl Keys {
    pub fn has(self, key: Key) -> bool {
        self.0 >> key as u32 & 1 != 0
    }
    pub fn set(&mut self, key: Key, down: bool) {
        self.0 = self.0 & !(1 << key as u32) | u128::from(down) << key as u32
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn iter(self) -> impl Iterator<Item = Key> {
        Key::ALL.iter().copied().filter(move |&k| self.has(k))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Buttons(u8);

impl Buttons {
    pub fn has(self, button: Button) -> bool {
        self.0 >> button as u32 & 1 != 0
    }
    pub fn set(&mut self, button: Button, down: bool) {
        self.0 = self.0 & !(1 << button as u32) | u8::from(down) << button as u32
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// What the player did up to a frame. `hear` every event, then `take` once for
/// each frame.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Input {
    /// Down now. A loss of the focus releases everything.
    pub keys: Keys,
    /// Went down since the last frame, also when it is up again by now.
    pub pressed: Keys,
    pub buttons: Buttons,
    pub clicked: Buttons,
    /// In pixels from the top left corner of the window. A drag can leave it.
    pub pointer: [f32; 2],
    /// Notches since the last frame, up and right positive.
    pub wheel: [f32; 2],
    /// In pixels. A hidden window keeps its last size here.
    pub size: [u32; 2],
    pub hidden: bool,
    pub active: bool,
    /// The player or the system asked for the end since the last frame.
    pub stop: bool,
}

impl Input {
    pub fn hear<W>(&mut self, event: Event<W>) {
        match event {
            Event::Shown(_) => self.hidden = false,
            Event::Gone => self.hidden = true,
            Event::Resized(size) => {
                self.hidden = size.contains(&0);
                if !self.hidden {
                    self.size = size
                }
            }
            Event::Active(active) => {
                self.active = active;
                if !active {
                    (self.keys, self.buttons) = Default::default()
                }
            }
            Event::Key { key, down, again } => {
                self.keys.set(key, down);
                if down && !again {
                    self.pressed.set(key, true)
                }
            }
            Event::Pointer(Pointer::Moved(at)) => self.pointer = at,
            Event::Pointer(Pointer::Button { button, down }) => {
                self.buttons.set(button, down);
                if down {
                    self.clicked.set(button, true)
                }
            }
            Event::Pointer(Pointer::Wheel(by)) => {
                self.wheel = [self.wheel[0] + by[0], self.wheel[1] + by[1]]
            }
            Event::Stop => self.stop = true,
        }
    }

    pub fn take(&mut self) -> Self {
        let taken = *self;
        *self = Self {
            pressed: Keys::default(),
            clicked: Buttons::default(),
            wheel: [0.; 2],
            stop: false,
            ..taken
        };
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(input: &mut Input, events: &[Event<()>]) -> Input {
        events.iter().for_each(|&e| input.hear(e));
        input.take()
    }
    fn key(key: Key, down: bool, again: bool) -> Event<()> {
        Event::Key { key, down, again }
    }
    fn button(button: Button, down: bool) -> Event<()> {
        Event::Pointer(Pointer::Button { button, down })
    }

    #[test]
    fn a_press_counts_in_one_frame_however_short_or_long_it_is() {
        let mut input = Input::default();
        let tap = [key(Key::X, true, false), key(Key::X, false, false)];
        let click = [
            button(Button::Forward, true),
            button(Button::Forward, false),
        ];
        let long = key(Key::NumpadEnter, true, false);
        let first = heard(&mut input, &[&tap[..], &click, &[long]].concat());
        assert_eq!(
            first.pressed.iter().collect::<Vec<_>>(),
            [Key::X, Key::NumpadEnter]
        );
        assert_eq!(first.keys.iter().collect::<Vec<_>>(), [Key::NumpadEnter]);
        assert!(first.clicked.has(Button::Forward) && first.buttons.is_empty());

        let second = heard(&mut input, &[key(Key::NumpadEnter, true, true)]);
        assert!(second.pressed.is_empty() && second.clicked.is_empty());
        assert!(second.keys.has(Key::NumpadEnter))
    }

    #[test]
    fn a_lost_focus_releases_what_no_event_will() {
        let mut input = Input::default();
        let down = [
            Event::Active(true),
            key(Key::W, true, false),
            button(Button::Left, true),
        ];
        assert!(heard(&mut input, &down).active);
        let away = heard(&mut input, &[Event::Active(false)]);
        assert!(!away.active && away.keys.is_empty() && away.buttons.is_empty())
    }

    #[test]
    fn a_minimised_window_keeps_its_size_for_the_layout() {
        let mut input = Input::default();
        let size = |v| Event::Resized(v);
        assert_eq!(heard(&mut input, &[size([640, 360])]).size, [640, 360]);
        let small = heard(&mut input, &[size([0, 0])]);
        assert_eq!((small.size, small.hidden), ([640, 360], true));
        assert!(!heard(&mut input, &[size([640, 360])]).hidden)
    }

    #[test]
    fn a_wheel_adds_up_and_a_stop_is_told_once() {
        let mut input = Input::default();
        let turn = |by| Event::Pointer(Pointer::Wheel(by));
        let events = [turn([0., 0.5]), turn([0.25, 0.5]), Event::Stop];
        let first = heard(&mut input, &events);
        assert_eq!((first.wheel, first.stop), ([0.25, 1.], true));
        assert_eq!(input.take(), Input::default())
    }
}
