//! One controller per local seat. A translated pad and its physical HID
//! reports must never contribute to the same frame.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Input {
    /// Accept both. XInput stands for a controller that both show.
    #[default]
    Auto,
    /// Only accept an XInput provider.
    XInput,
    /// Only accept native reports.
    DualSense,
    /// Accept both. Native reports stand for a controller that both show.
    PreferDualSense,
}

impl Input {
    fn accepts(self, family: Family) -> bool {
        match self {
            Self::Auto | Self::PreferDualSense => true,
            Self::XInput => family == Family::Xbox,
            Self::DualSense => family == Family::DualSense,
        }
    }

    fn rank(self, family: Family) -> u8 {
        let native = family == Family::DualSense;
        u8::from(if self == Self::Auto { native } else { !native })
    }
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

    /// Stays the same between versions, so a settings file can hold it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Menu => "Menu",
            Self::View => "View",
            Self::LeftStick => "LeftStick",
            Self::RightStick => "RightStick",
            Self::LeftBumper => "LeftBumper",
            Self::RightBumper => "RightBumper",
            Self::South => "South",
            Self::East => "East",
            Self::West => "West",
            Self::North => "North",
            Self::LeftTrigger => "LeftTrigger",
            Self::RightTrigger => "RightTrigger",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }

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

/// What the pad itself says, for a game with a dead zone or a threshold of its
/// own. A stick at rest is close to the middle and seldom on it. Its axes point
/// right and up like those of `State` and go from -1 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Raw {
    pub left: [f32; 2],
    pub right: [f32; 2],
    /// How far each trigger is pulled, from 0 to 1.
    pub triggers: [f32; 2],
}

/// Both sticks use right/up positive axes after a circular dead zone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    held: u16,
    pub left: [f32; 2],
    pub right: [f32; 2],
    pub raw: Raw,
}

const LEFT_STICK: u32 = 1 << 16;
const RIGHT_STICK: u32 = 1 << 17;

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
        self.moved() == 0
    }
    /// Without the parts in `waits`, one bit for each button and stick. A part
    /// that is at rest leaves the mask, so start with all bits set.
    pub fn rested(self, waits: &mut u32) -> Self {
        *waits &= self.moved();
        self.without(*waits)
    }
    pub(super) fn moved(self) -> u32 {
        let part = |push: [f32; 2], bit| if push == [0.; 2] { 0 } else { bit };
        u32::from(self.held) | part(self.left, LEFT_STICK) | part(self.right, RIGHT_STICK)
    }
    pub(super) fn without(mut self, parts: u32) -> Self {
        self.held &= !parts as u16;
        if parts & LEFT_STICK != 0 {
            (self.left, self.raw.left) = ([0.; 2], [0.; 2]);
        }
        if parts & RIGHT_STICK != 0 {
            (self.right, self.raw.right) = ([0.; 2], [0.; 2]);
        }
        for (i, pull) in self.raw.triggers.iter_mut().enumerate() {
            if parts & (1 << (Button::LeftTrigger as usize + i)) != 0 {
                *pull = 0.;
            }
        }
        self
    }
    fn pressed_since(self, old: Self) -> bool {
        let far = |s: [f32; 2]| s[0].hypot(s[1]) > 0.5;
        self.held & !old.held != 0
            || far(self.left) && !far(old.left)
            || far(self.right) && !far(old.right)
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
        let push = |v: i16| (f32::from(v) / 32767.).max(-1.);
        Self {
            held,
            left: stick(lx, ly, 7849.),
            right: stick(rx, ry, 8689.),
            raw: Raw {
                left: [push(lx), push(ly)],
                right: [push(rx), push(ry)],
                triggers: triggers.map(|v| f32::from(v) / 255.),
            },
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
        let mut state = Self::xinput(
            mask,
            [pressure(0), pressure(1)],
            [
                axis(0),
                axis(1).saturating_neg(),
                axis(2),
                axis(3).saturating_neg(),
            ],
        );
        state.raw.triggers = [trigger[0], trigger[1]].map(|v| f32::from(v) / 255.);
        Some(state)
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

/// What one provider reports for one device. A translator can show the same
/// controller a second time under another family.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub family: Family,
    pub id: usize,
    pub state: State,
}

// A translator passes a press on a little later, often one frame. Waiting this long tells
// its copy from a second controller.
const ECHO: Duration = Duration::from_millis(50);

struct Track {
    family: Family,
    id: usize,
    state: State,
    waits: u32,
    began: Option<Instant>,
    busy: Option<Instant>,
    asked: Option<Instant>,
}

impl Track {
    fn new(source: &Source) -> Self {
        Self {
            family: source.family,
            id: source.id,
            state: State::default(),
            waits: u32::MAX,
            began: None,
            busy: None,
            asked: None,
        }
    }

    fn is(&self, source: &Source) -> bool {
        (self.family, self.id) == (source.family, source.id)
    }

    fn seen(&self) -> State {
        self.state.without(self.waits)
    }

    fn active(&self) -> bool {
        !self.seen().neutral()
    }

    fn feed(&mut self, state: State, now: Instant) {
        let old = self.seen();
        self.state = state;
        self.waits &= state.moved();
        if !self.active() {
            self.began = None;
            return;
        }
        self.began.get_or_insert(now);
        self.busy = Some(now);
        if self.seen().pressed_since(old) {
            self.asked = Some(now);
        }
    }
}

/// The controller used last holds the seat, so another one can stay connected.
/// Each button, trigger and stick of a source counts only after it was at rest
/// once. A disconnect emits a release even if another device is already
/// reporting a press.
#[derive(Default)]
pub struct Seat {
    tracks: Vec<Track>,
    current: Option<(Family, usize)>,
    used: bool,
}

impl Seat {
    /// Require every part of every source to rest again, for example after a
    /// focus loss, but remember which source was used last.
    pub fn reset(&mut self) {
        self.tracks.clear();
    }

    pub fn sample(
        &mut self,
        input: Input,
        now: Instant,
        sources: &[Source],
    ) -> (Option<Family>, State) {
        self.tracks.retain(|t| sources.iter().any(|s| t.is(s)));
        for source in sources.iter().filter(|s| input.accepts(s.family)) {
            let at = self.tracks.iter().position(|t| t.is(source));
            let at = at.unwrap_or_else(|| {
                self.tracks.push(Track::new(source));
                self.tracks.len() - 1
            });
            self.tracks[at].feed(source.state, now);
        }
        self.tracks.retain(|t| input.accepts(t.family));
        self.tracks.sort_by_key(|t| input.rank(t.family));

        let mut at = self
            .tracks
            .iter()
            .position(|t| self.current == Some((t.family, t.id)));
        if at.is_none() {
            if self.current.is_some() {
                for t in &mut self.tracks {
                    t.waits = t.state.moved();
                    (t.began, t.asked) = (None, None)
                }
            }
            self.used = false;
        }
        if !self.used {
            at = (!self.tracks.is_empty()).then_some(0);
        }
        if let Some(from) = at {
            let to = self.contest(input, now, from);
            self.used |= to != from || self.tracks[to].active();
            at = Some(to);
        }
        let holder = at.map(|i| &self.tracks[i]);
        self.current = holder.map(|t| (t.family, t.id));
        (
            holder.map(|t| t.family),
            holder.map(Track::seen).unwrap_or_default(),
        )
    }

    fn contest(&mut self, input: Input, now: Instant, from: usize) -> usize {
        let holder = &self.tracks[from];
        let (rank, active) = (input.rank(holder.family), holder.active());
        let (began, busy) = (holder.began, holder.busy);
        let near = |at: Option<Instant>, asked: Instant| at.is_some_and(|t| t + ECHO >= asked);
        let mut to = from;
        for (i, track) in self.tracks.iter_mut().enumerate() {
            let Some(asked) = track.asked.filter(|_| i != from) else {
                continue;
            };
            let echo = near(busy, asked);
            let wins = if input.rank(track.family) < rank {
                if active { near(began, asked) } else { !echo }
            } else if !echo && now < asked + ECHO {
                continue;
            } else {
                !echo
            };
            track.asked = None;
            if wins && to == from {
                to = i;
            }
        }
        self.tracks[from].asked = None;
        to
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
    fn a_name_in_a_settings_file_gives_its_button_back() {
        for button in Button::ALL {
            assert_eq!(button.name(), format!("{button:?}"));
            assert_eq!(Button::named(button.name()), Some(button));
        }
        assert_eq!(Button::named("A"), None);
    }

    #[test]
    fn a_small_push_is_only_in_the_raw_values() {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
        let xbox = State::xinput(0, [30, 0], [4000, -5000, 0, 8000]);
        assert!(xbox.neutral());
        assert!(near(xbox.raw.left, [4000. / 32767., -5000. / 32767.]));
        assert!(near(xbox.raw.right, [0., 8000. / 32767.]));
        assert!(near(xbox.raw.triggers, [30. / 255., 0.]));
        assert_eq!(State::xinput(0, [0; 2], [i16::MIN; 4]).raw.left, [-1.; 2]);

        let mut report = [1, 128, 128, 128, 128, 8, 0, 0, 0, 0];
        assert!(State::dualsense(&report).unwrap().neutral());
        (report[2], report[6], report[8]) = (112, 4, 9);
        let pad = State::dualsense(&report).unwrap();
        assert!(pad.held(LeftTrigger) && pad.left == [0.; 2]);
        assert!(pad.raw.left[1] > 0.1 && pad.raw.left[1] < 0.13);
        assert!(near(pad.raw.triggers, [9. / 255., 0.]))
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
            assert_eq!((actual.held, actual.left), (expected.held, expected.left));
            assert_eq!(actual.right, [0.; 2]);
            assert_eq!(actual.raw.triggers, [1., 0.]);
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

    const X: Family = Family::Xbox;
    const D: Family = Family::DualSense;

    fn press() -> State {
        State::xinput(0x1000, [0; 2], [0; 4])
    }

    struct Desk {
        seat: Seat,
        start: Instant,
        input: Input,
    }

    impl Desk {
        fn new(input: Input) -> Self {
            Self {
                seat: Seat::default(),
                start: Instant::now(),
                input,
            }
        }

        fn at(&mut self, ms: u64, pads: &[(Family, usize, State)]) -> (Option<Family>, State) {
            let pads = pads
                .iter()
                .map(|&(family, id, state)| Source { family, id, state })
                .collect::<Vec<_>>();
            let now = self.start + Duration::from_millis(ms);
            self.seat.sample(self.input, now, &pads)
        }
    }

    #[test]
    fn a_source_needs_a_release_before_it_counts() {
        let (rest, held) = (State::default(), press());
        let mut desk = Desk::new(Input::PreferDualSense);
        assert_eq!(desk.at(0, &[(X, 1, held)]), (Some(X), rest));
        desk.at(10, &[(X, 1, rest)]);
        assert_eq!(desk.at(20, &[(X, 1, held)]), (Some(X), held));
        assert_eq!(desk.at(200, &[(X, 1, held), (D, 3, held)]), (Some(X), held));
        desk.at(210, &[(X, 1, rest), (D, 3, rest)]);
        assert_eq!(desk.at(280, &[(X, 1, rest), (D, 3, held)]), (Some(D), held));
        assert_eq!(desk.at(290, &[(X, 1, held), (D, 3, held)]), (Some(D), held));
        assert_eq!(desk.at(360, &[(X, 1, held)]), (Some(X), rest));
        desk.at(370, &[(X, 1, rest)]);
        assert_eq!(desk.at(380, &[(X, 1, held)]), (Some(X), held));
        assert_eq!(desk.at(390, &[]), (None, rest));

        desk.at(400, &[(D, 3, rest)]);
        assert_eq!(desk.at(410, &[(D, 3, held)]), (Some(D), held));
        desk.seat.reset();
        assert_eq!(desk.at(420, &[(D, 3, held)]), (Some(D), rest));
        desk.input = Input::XInput;
        assert_eq!(desk.at(430, &[(D, 3, rest)]), (None, rest));
    }

    #[test]
    fn a_worn_stick_or_a_held_trigger_silences_only_itself() {
        let rest = State::default();
        let worn = |mask| State::xinput(mask, [0; 2], [0, 0, 19000, 0]);
        let pulled = |mask| State::xinput(mask, [0, 200], [0; 4]);
        for (idle, both) in [(worn(0), worn(0x1000)), (pulled(0), pulled(0x1000))] {
            let mut desk = Desk::new(Input::Auto);
            for now in [0, 1000] {
                assert_eq!(desk.at(now, &[(X, 0, idle)]), (Some(X), rest));
                assert_eq!(desk.at(now + 10, &[(X, 0, both)]), (Some(X), press()));
                assert_eq!(desk.at(now + 20, &[(X, 0, idle)]), (Some(X), rest));
                desk.at(now + 30, &[(X, 0, rest)]);
                assert_eq!(desk.at(now + 40, &[(X, 0, both)]), (Some(X), both));
                desk.seat.reset();
            }
        }
    }

    #[test]
    fn a_button_held_over_a_focus_change_counts_after_its_release() {
        let (rest, south) = (State::default(), press());
        let [east, both] = [0x2000, 0x3000].map(|mask| State::xinput(mask, [0; 2], [0; 4]));
        let mut desk = Desk::new(Input::Auto);
        desk.at(0, &[(X, 0, rest)]);
        assert_eq!(desk.at(10, &[(X, 0, south)]), (Some(X), south));
        desk.seat.reset();
        for (now, state, seen) in [
            (20, south, rest),
            (30, both, east),
            (40, east, east),
            (50, both, both),
        ] {
            assert_eq!(desk.at(now, &[(X, 0, state)]), (Some(X), seen));
        }
    }

    #[test]
    fn a_worn_stick_does_not_keep_the_seat() {
        let rest = State::default();
        let worn = |mask| State::xinput(mask, [0; 2], [0, 0, 19000, 0]);
        let mut desk = Desk::new(Input::PreferDualSense);
        desk.at(0, &[(X, 0, worn(0)), (D, 5, rest)]);
        for now in [10, 70] {
            desk.at(now, &[(X, 0, worn(0x1000)), (D, 5, rest)]);
        }
        let idle = desk.at(80, &[(X, 0, worn(0)), (D, 5, rest)]);
        assert_eq!(idle, (Some(X), rest));
        let other = desk.at(200, &[(X, 0, worn(0)), (D, 5, press())]);
        assert_eq!(other, (Some(D), press()));
    }

    #[test]
    fn a_resting_pad_does_not_silence_the_one_in_use() {
        let (rest, held) = (State::default(), press());
        for input in [Input::Auto, Input::PreferDualSense] {
            for pads in [[(X, 0), (D, 9)], [(D, 7), (D, 9)], [(X, 0), (X, 1)]] {
                let mut desk = Desk::new(input);
                let mut now = 0;
                let mut step = |used: usize, state: State| {
                    now += 10;
                    let all = [0, 1].map(|i| {
                        let (family, id) = pads[i];
                        (family, id, if i == used { state } else { rest })
                    });
                    desk.at(now, &all)
                };
                step(0, rest);
                for used in [0, 1, 0, 1, 1] {
                    let mut seen = Vec::new();
                    for _ in 0..8 {
                        seen.push(step(used, held));
                    }
                    assert_eq!(seen[7], (Some(pads[used].0), held));
                    assert!(seen.is_sorted_by_key(|s| s.1 == held));
                    for _ in 0..8 {
                        assert_eq!(step(used, rest), (Some(pads[used].0), rest));
                    }
                }
                for used in [0, 1] {
                    step(used, held);
                    for _ in 0..8 {
                        step(used, rest);
                    }
                    assert_eq!(step(used, held), (Some(pads[used].0), held));
                    for _ in 0..8 {
                        step(used, rest);
                    }
                }
                desk.seat.reset();
                let all = pads.map(|(family, id)| (family, id, rest));
                assert_eq!(desk.at(5000, &all).0, Some(pads[1].0));
            }
        }
    }

    #[test]
    fn a_translated_pad_stays_one_pad_with_one_press() {
        let (rest, held) = (State::default(), press());
        for (input, family) in [(Input::Auto, X), (Input::PreferDualSense, D)] {
            for (late, frame) in [(-40, 8), (-16, 8), (0, 8), (16, 8), (33, 33), (16, 66)] {
                for alone in [0, 1000] {
                    let mut desk = Desk::new(input);
                    let (mut presses, mut last) = (0, rest);
                    for at in (0_i64..3000).step_by(frame) {
                        let state = |late: i64| {
                            let at = at - late;
                            if at > 0 && at % 200 > 100 { held } else { rest }
                        };
                        let native = (D, 5, state(0.max(-late)));
                        let copy = (X, 0, state(0.max(late)));
                        let (best, other) = if family == D {
                            (native, copy)
                        } else {
                            (copy, native)
                        };
                        let both = [best, other];
                        let pads = if at < alone { &both[1..] } else { &both };
                        let (seen, now) = desk.at(at as u64, pads);
                        if alone == 0 {
                            assert_eq!((seen, now), (Some(family), best.2));
                        }
                        presses += u32::from(now == held && last == rest);
                        last = now;
                        if at > alone + 200 {
                            assert_eq!(seen, Some(family), "{input:?} {late} {frame} {at}");
                        }
                    }
                    assert_eq!(presses, 15, "{input:?} {late} {frame} {alone}");
                }
            }
        }
    }

    #[test]
    fn a_tap_that_ends_before_its_copy_begins_is_one_press() {
        let (rest, held) = (State::default(), press());
        for (input, first) in [(Input::Auto, D), (Input::PreferDualSense, X)] {
            let copy = if first == D { X } else { D };
            for late in (0..=40).step_by(8) {
                let mut desk = Desk::new(input);
                let (mut presses, mut last) = (0, rest);
                for at in (0..3000).step_by(8) {
                    let state = |at: u64| if at % 200 >= 176 { held } else { rest };
                    let pads = [
                        (first, 1, state(at)),
                        (copy, 2, state(at.saturating_sub(late))),
                    ];
                    let shown = if at < 1000 { 1 } else { 2 };
                    let (_, now) = desk.at(at, &pads[..shown]);
                    presses += u32::from(now == held && last == rest);
                    last = now;
                }
                assert_eq!(presses, 15, "{input:?} {late}");
            }
        }
    }

    #[test]
    fn mappings_do_not_alias() {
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
