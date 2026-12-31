use std::{io, path::Path, time::Duration};

pub mod beat;
pub mod bind;
pub mod input;

#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Event<W> {
    Shown(W),
    /// The system takes the window. Whatever draws into it has to let go before
    /// the next call of `next`, which answers this event.
    Gone,
    /// In pixels, `[0, 0]` while the window is minimised.
    Resized([u32; 2]),
    Active(bool),
    Key {
        key: Key,
        down: bool,
        again: bool,
    },
    Pointer(Pointer),
    Stop,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pointer {
    Moved([f32; 2]),
    Button { button: Button, down: bool },
    Wheel([f32; 2]),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

macro_rules! keys {
    ($($key:ident)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        #[non_exhaustive]
        pub enum Key {
            $($key,)*
        }
        impl Key {
            pub const ALL: &[Self] = &[$(Self::$key),*];

            // Stays the same between versions, so a settings file can hold it.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$key => stringify!($key),)*
                }
            }
            pub fn named(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|k| k.name() == name)
            }
        }
    };
}
keys! {
    A
    B
    C
    D
    E
    F
    G
    H
    I
    J
    K
    L
    M
    N
    O
    P
    Q
    R
    S
    T
    U
    V
    W
    X
    Y
    Z
    Digit0
    Digit1
    Digit2
    Digit3
    Digit4
    Digit5
    Digit6
    Digit7
    Digit8
    Digit9
    F1
    F2
    F3
    F4
    F5
    F6
    F7
    F8
    F9
    F10
    F11
    F12
    ArrowDown
    ArrowLeft
    ArrowRight
    ArrowUp
    Escape
    Enter
    Space
    Tab
    Backspace
    ShiftLeft
    ShiftRight
    ControlLeft
    ControlRight
    AltLeft
    AltRight
    PageUp
    PageDown
    Home
    End
    Insert
    Delete
    Comma
    Period
    Minus
    Equal
    Slash
    Semicolon
    Quote
    BracketLeft
    BracketRight
    Backslash
    Backquote
    IntlBackslash
    IntlRo
    IntlYen
    Numpad0
    Numpad1
    Numpad2
    Numpad3
    Numpad4
    Numpad5
    Numpad6
    Numpad7
    Numpad8
    Numpad9
    NumpadAdd
    NumpadSubtract
    NumpadMultiply
    NumpadDivide
    NumpadDecimal
    NumpadEnter
}

pub trait Shell {
    type Window;

    fn next(&mut self, wait: Option<Duration>) -> Option<Event<Self::Window>>;
    fn read(&self, name: &str) -> io::Result<Vec<u8>>;
    fn folder(&self) -> &Path;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_a_settings_file_gives_its_key_back() {
        assert_eq!(Key::ALL.first(), Some(&Key::A));
        assert_eq!(Key::ALL.last(), Some(&Key::NumpadEnter));
        for &key in Key::ALL {
            assert_eq!(key.name(), format!("{key:?}"));
            assert_eq!(Key::named(key.name()), Some(key))
        }
        for unknown in ["", "w", "W ", "KeyW", "1"] {
            assert_eq!(Key::named(unknown), None, "{unknown}")
        }
    }
}
