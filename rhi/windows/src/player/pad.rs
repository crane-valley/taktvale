//! One controller per local seat. A translated pad and its physical HID
//! reports must never contribute to the same frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Input {
    #[default]
    Auto,
    /// Only accept an XInput provider.
    XInput,
    /// Only accept native reports.
    DualSense,
    /// Keep an XInput fallback when native reports are unavailable.
    PreferDualSense,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Family {
    Xbox,
    DualSense,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    Menu,
    View,
    LeftStick,
    RightStick,
    LeftBumper,
    RightBumper,
    South,
    East,
    West,
    North,
    LeftTrigger,
    RightTrigger,
}
impl Button {
    pub const ALL: [Self; 16] = [
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::Menu,
        Self::View,
        Self::LeftStick,
        Self::RightStick,
        Self::LeftBumper,
        Self::RightBumper,
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::LeftTrigger,
        Self::RightTrigger,
    ];
    /// Compact prompt for a Unicode-capable surface. Keep `label` for
    /// stroke fonts and for systems that lack the symbol.
    pub fn symbol(self, family: Family) -> &'static str {
        match (self, family) {
            (Self::Up, _) => "↑",
            (Self::Down, _) => "↓",
            (Self::Left, _) => "←",
            (Self::Right, _) => "→",
            (Self::South, Family::DualSense) => "×",
            (Self::East, Family::DualSense) => "○",
            (Self::West, Family::DualSense) => "□",
            (Self::North, Family::DualSense) => "△",
            _ => self.label(family),
        }
    }

    pub fn label(self, family: Family) -> &'static str {
        let pair = match self {
            Self::Up => ["Up"; 2],
            Self::Down => ["Down"; 2],
            Self::Left => ["Left"; 2],
            Self::Right => ["Right"; 2],
            Self::Menu => ["Menu", "Options"],
            Self::View => ["View", "Create"],
            Self::LeftStick => ["LS", "L3"],
            Self::RightStick => ["RS", "R3"],
            Self::LeftBumper => ["LB", "L1"],
            Self::RightBumper => ["RB", "R1"],
            Self::South => ["A", "Cross"],
            Self::East => ["B", "Circle"],
            Self::West => ["X", "Square"],
            Self::North => ["Y", "Triangle"],
            Self::LeftTrigger => ["LT", "L2"],
            Self::RightTrigger => ["RT", "R2"],
        };
        pair[usize::from(family == Family::DualSense)]
    }
}

/// Both sticks use right/up positive axes after a circular dead zone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    held: u16,
    pub left: [f32; 2],
    pub right: [f32; 2],
}

fn stick(x: i16, y: i16, dead: f32) -> [f32; 2] {
    let x = f32::from(x);
    let y = f32::from(y);
    let radius = x.hypot(y);
    if radius <= dead {
        return [0.; 2];
    }
    let scale = (radius.min(32767.) - dead) / ((32767. - dead) * radius);
    [x * scale, y * scale]
}

impl State {
    #[cfg(windows)]
    pub(super) fn buttons(self) -> u16 {
        self.held
    }
    pub fn held(self, key: Button) -> bool {
        self.held & (1 << key as u32) != 0
    }
    pub fn neutral(self) -> bool {
        self == Self::default()
    }

    pub fn xinput(mask: u16, triggers: [u8; 2], axes: [i16; 4]) -> Self {
        let [lx, ly, rx, ry] = axes;
        // The high face bits skip two reserved XInput bits.
        let mut held = mask & 0x3ff | (mask & 0xf000) >> 2;
        for (i, pressure) in triggers.into_iter().enumerate() {
            if pressure > 30 {
                held |= 1 << (Button::LeftTrigger as usize + i);
            }
        }
        Self {
            held,
            left: stick(lx, ly, 7849.),
            right: stick(rx, ry, 8689.),
        }
    }

    /// Accept the USB state, Bluetooth basic (including Windows padding)
    /// and Bluetooth extended input reports. Never switch device modes.
    pub fn dualsense(bytes: &[u8]) -> Option<Self> {
        let (axes, trigger, buttons) = match (bytes.first()?, bytes.len()) {
            (1, 10 | 78) => (&bytes[1..5], &bytes[8..10], &bytes[5..8]),
            (1, 64) => (&bytes[1..5], &bytes[5..7], &bytes[8..11]),
            (0x31, 78) if crc(&bytes[..74]).to_le_bytes() == bytes[74..] => {
                (&bytes[2..6], &bytes[6..8], &bytes[9..12])
            }
            _ => return None,
        };
        let hat = buttons[0] & 15;
        let mut mask = *([1, 9, 8, 10, 2, 6, 4, 5, 0].get(hat as usize)?);
        let b = buttons[1];
        for (down, bit) in [
            (buttons[0] & 16, 0x4000),
            (buttons[0] & 32, 0x1000),
            (buttons[0] & 64, 0x2000),
            (buttons[0] & 128, 0x8000),
            (b & 1, 0x100),
            (b & 2, 0x200),
            (b & 16, 0x20),
            (b & 32, 0x10),
            (b & 64, 0x40),
            (b & 128, 0x80),
        ] {
            if down != 0 {
                mask |= bit;
            }
        }
        let axis = |i: usize| ((i32::from(axes[i]) * 257) - 32768) as i16;
        let pressure = |i: usize| if b & (4 << i) != 0 { 255 } else { trigger[i] };
        Some(Self::xinput(
            mask,
            [pressure(0), pressure(1)],
            [
                axis(0),
                axis(1).saturating_neg(),
                axis(2),
                axis(3).saturating_neg(),
            ],
        ))
    }
}

fn crc(data: &[u8]) -> u32 {
    let mut sum = u32::MAX;
    for byte in std::iter::once(&0xa1_u8).chain(data) {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            sum = (sum >> 1) ^ if sum & 1 == 1 { 0xedb88320 } else { 0 };
        }
    }
    !sum
}

/// Arm a new source only after it has returned to neutral. A disconnect
/// emits a release even if another device is already reporting a press.
#[derive(Default)]
pub struct Seat {
    current: Option<(Family, usize)>,
    armed: bool,
}

impl Seat {
    pub fn sample(
        &mut self,
        input: Input,
        xbox: Option<(usize, State)>,
        sony: Option<(usize, State)>,
    ) -> (Option<Family>, State) {
        let xbox = xbox.map(|(id, s)| ((Family::Xbox, id), s));
        let sony = sony.map(|(id, s)| ((Family::DualSense, id), s));
        let current = match input {
            Input::Auto => xbox.or(sony),
            Input::PreferDualSense => sony.or(xbox),
            Input::XInput => xbox,
            Input::DualSense => sony,
        };
        let source = current.map(|(device, _)| device);
        if source != self.current {
            self.armed = false;
            self.current = source;
        }
        let state = current.map_or_else(State::default, |(_, s)| s);
        self.armed |= state.neutral();
        (
            source.map(|s| s.0),
            if self.armed { state } else { State::default() },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Button::*;

    #[test]
    fn prompts_keep_button_positions_for_the_selected_family() {
        let face = [South, East, West, North];
        assert_eq!(face.map(|b| b.symbol(Family::Xbox)), ["A", "B", "X", "Y"]);
        assert_eq!(
            face.map(|b| b.symbol(Family::DualSense)),
            ["×", "○", "□", "△"]
        );
        for family in [Family::Xbox, Family::DualSense] {
            assert_eq!(
                [Up, Right, Down, Left].map(|b| b.symbol(family)),
                ["↑", "→", "↓", "←"]
            );
        }
    }

    #[test]
    fn both_transports_agree_on_directions_buttons_and_triggers() {
        let short = [1, 0, 255, 128, 128, 0x21, 0x25, 0, 255, 0];
        let mut usb = [0; 64];
        usb[..11].copy_from_slice(&[1, 0, 255, 128, 128, 255, 0, 0, 0x21, 0x25, 0]);
        let mut padded = [0; 78];
        padded[..10].copy_from_slice(&short);
        let mut bt = [0; 78];
        bt[0] = 0x31;
        bt[2..12].copy_from_slice(&usb[1..11]);
        // Fixed CRC-32 over the Bluetooth input prefix and the first 74 bytes.
        bt[74..].copy_from_slice(&0x1c67_7e20_u32.to_le_bytes());
        let expected = State::xinput(0x1119, [255, 0], [i16::MIN, -32767, 0, 0]);
        for input in [&short[..], &usb, &padded, &bt] {
            let actual = State::dualsense(input).unwrap();
            assert_eq!(actual, expected);
            assert!(actual.left[0] < -0.7 && actual.left[1] < -0.7);
            assert_eq!(
                Button::ALL
                    .into_iter()
                    .filter(|&b| actual.held(b))
                    .collect::<Vec<_>>(),
                [Up, Right, Menu, LeftBumper, South, LeftTrigger]
            );
        }
        assert_eq!(State::dualsense(&short[..9]), None);
        usb[8] = 15;
        assert_eq!(State::dualsense(&usb), None);
        bt[3] ^= 1;
        assert_eq!(State::dualsense(&bt), None);
        assert!(State::xinput(0xc00, [30, 1], [6500, 2000, 0, 8000]).neutral());
    }

    #[test]
    fn preference_can_fall_back_but_a_new_source_needs_a_release() {
        let mut seat = Seat::default();
        let rest = State::default();
        let held = State::xinput(0x1000, [0; 2], [0; 4]);
        let sample = |seat: &mut Seat, x, s| seat.sample(Input::PreferDualSense, Some((1, x)), s);
        assert_eq!(sample(&mut seat, rest, None), (Some(Family::Xbox), rest));
        assert_eq!(sample(&mut seat, held, None), (Some(Family::Xbox), held));
        assert_eq!(
            sample(&mut seat, held, Some((3, held))),
            (Some(Family::DualSense), rest)
        );
        sample(&mut seat, held, Some((3, rest)));
        assert_eq!(
            sample(&mut seat, rest, Some((3, held))),
            (Some(Family::DualSense), held)
        );
        assert_eq!(sample(&mut seat, held, None), (Some(Family::Xbox), rest));
    }

    #[test]
    fn mappings_do_not_alias_or_double_count_a_translated_pad() {
        let mut seat = Seat::default();
        let idle = State::default();
        let press = State::xinput(0x1000, [0; 2], [0; 4]);
        assert!(
            seat.sample(Input::Auto, Some((0, press)), Some((2, press)))
                .1
                .neutral()
        );
        seat.sample(Input::Auto, Some((0, idle)), Some((2, press)));
        assert_eq!(
            seat.sample(Input::Auto, Some((0, press)), Some((2, press))),
            (Some(Family::Xbox), press)
        );
        assert!(seat.sample(Input::Auto, None, Some((2, press))).1.neutral());
        seat.sample(Input::Auto, None, Some((2, idle)));
        assert_eq!(
            seat.sample(Input::DualSense, Some((0, idle)), Some((2, press))),
            (Some(Family::DualSense), press)
        );
        assert_eq!(
            seat.sample(Input::XInput, None, Some((2, press))),
            (None, idle)
        );
        assert!(seat.sample(Input::Auto, Some((1, press)), None).1.neutral());
        for (index, button) in Button::ALL.into_iter().enumerate() {
            let bit = match index {
                0..=9 => 1 << index,
                10..=13 => 1 << (index + 2),
                _ => 0,
            };
            let frame = State::xinput(
                bit,
                [u8::from(index == 14) * 255, u8::from(index == 15) * 255],
                [0; 4],
            );
            assert!(frame.held(button));
            assert_eq!(Button::ALL.iter().filter(|&&b| frame.held(b)).count(), 1);
        }
    }
}
