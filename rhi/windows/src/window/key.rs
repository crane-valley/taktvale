use taktvale_shell::Key::{self, *};

pub fn code(key: Key) -> Option<u16> {
    (0..0x200).find(|&code| at(code) == Some(key))
}

pub fn at(code: u16) -> Option<Key> {
    Some(match code {
        0x01 => Escape,
        0x02 => Digit1,
        0x03 => Digit2,
        0x04 => Digit3,
        0x05 => Digit4,
        0x06 => Digit5,
        0x07 => Digit6,
        0x08 => Digit7,
        0x09 => Digit8,
        0x0a => Digit9,
        0x0b => Digit0,
        0x0c => Minus,
        0x0d => Equal,
        0x0e => Backspace,
        0x0f => Tab,
        0x10 => Q,
        0x11 => W,
        0x12 => E,
        0x13 => R,
        0x14 => T,
        0x15 => Y,
        0x16 => U,
        0x17 => I,
        0x18 => O,
        0x19 => P,
        0x1a => BracketLeft,
        0x1b => BracketRight,
        0x1c => Enter,
        0x1d => ControlLeft,
        0x1e => A,
        0x1f => S,
        0x20 => D,
        0x21 => F,
        0x22 => G,
        0x23 => H,
        0x24 => J,
        0x25 => K,
        0x26 => L,
        0x27 => Semicolon,
        0x28 => Quote,
        0x29 => Backquote,
        0x2a => ShiftLeft,
        0x2b => Backslash,
        0x2c => Z,
        0x2d => X,
        0x2e => C,
        0x2f => V,
        0x30 => B,
        0x31 => N,
        0x32 => M,
        0x33 => Comma,
        0x34 => Period,
        0x35 => Slash,
        // An IME may set the extended bit of this key.
        0x36 | 0x136 => ShiftRight,
        0x37 => NumpadMultiply,
        0x38 => AltLeft,
        0x39 => Space,
        0x3b => F1,
        0x3c => F2,
        0x3d => F3,
        0x3e => F4,
        0x3f => F5,
        0x40 => F6,
        0x41 => F7,
        0x42 => F8,
        0x43 => F9,
        0x44 => F10,
        0x47 => Numpad7,
        0x48 => Numpad8,
        0x49 => Numpad9,
        0x4a => NumpadSubtract,
        0x4b => Numpad4,
        0x4c => Numpad5,
        0x4d => Numpad6,
        0x4e => NumpadAdd,
        0x4f => Numpad1,
        0x50 => Numpad2,
        0x51 => Numpad3,
        0x52 => Numpad0,
        0x53 => NumpadDecimal,
        0x56 => IntlBackslash,
        0x57 => F11,
        0x58 => F12,
        0x73 => IntlRo,
        0x7d => IntlYen,
        0x11c => NumpadEnter,
        0x11d => ControlRight,
        0x135 => NumpadDivide,
        0x138 => AltRight,
        0x147 => Home,
        0x148 => ArrowUp,
        0x149 => PageUp,
        0x14b => ArrowLeft,
        0x14d => ArrowRight,
        0x14f => End,
        0x150 => ArrowDown,
        0x151 => PageDown,
        0x152 => Insert,
        0x153 => Delete,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_row_of_keys_is_a_row_of_codes() {
        let rows = [
            (0x02, "Digit", "1234567890"),
            (0x10, "", "QWERTYUIOP"),
            (0x1e, "", "ASDFGHJKL"),
            (0x2c, "", "ZXCVBNM"),
            (0x3b, "F", "123456789"),
            (0x47, "Numpad", "789"),
            (0x4b, "Numpad", "456"),
            (0x4f, "Numpad", "1230"),
        ];
        for (first, before, row) in rows {
            for (code, name) in (first..).zip(row.chars()) {
                let key = at(code).map(|k| format!("{k:?}"));
                assert_eq!(key, Some(format!("{before}{name}")), "{code:#x}")
            }
        }
    }

    #[test]
    fn every_key_has_a_code() {
        for &key in Key::ALL {
            assert_eq!(code(key).and_then(at), Some(key))
        }
    }

    #[test]
    fn only_the_right_shift_has_two_codes() {
        let mut seen = HashSet::new();
        let twice: Vec<_> = (0..0x200)
            .filter_map(at)
            .filter(|k| !seen.insert(*k))
            .collect();
        assert_eq!(twice, [ShiftRight])
    }
}
