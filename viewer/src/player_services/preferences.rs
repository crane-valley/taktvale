use super::{pad::SLOTS, strings::Text};
use serde::{Deserialize, Serialize};
use taktvale_windows::player::{
    Inactive, Language,
    pad::{Family, Input},
};

#[derive(Clone, Copy, PartialEq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Background {
    #[default]
    Pause,
    Continue,
    Reduce,
}
impl From<Background> for Inactive {
    fn from(value: Background) -> Self {
        match value {
            Background::Pause => Self::Pause,
            Background::Continue => Self::Continue,
            Background::Reduce => Self::Reduce,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Controller {
    #[default]
    Auto,
    Xbox,
    DualSense,
    SteamSony,
}

impl Controller {
    pub fn source(self) -> Input {
        match self {
            // Keep a usable pad when changing preferences or unplugging a device.
            Self::DualSense => Input::PreferDualSense,
            Self::Auto | Self::Xbox | Self::SteamSony => Input::Auto,
        }
    }
    pub fn prompts(self, current: Option<Family>) -> Family {
        match self {
            Self::Auto => current.unwrap_or(Family::Xbox),
            Self::Xbox => Family::Xbox,
            Self::DualSense | Self::SteamSony => Family::DualSense,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preferences {
    pub language: String,
    pub borderless: bool,
    pub background: Background,
    pub controller: Controller,
    pub text_size: u8,
    pub sensitivity: u8,
    pub toggle: bool,
    pub frame_cap: Option<u16>,
    pub pad: [u8; SLOTS.len()],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: String::from("system"),
            borderless: false,
            background: Background::Pause,
            controller: Controller::Auto,
            text_size: 100,
            sensitivity: 100,
            toggle: false,
            frame_cap: None,
            pad: std::array::from_fn(|i| i as u8),
        }
    }
}

pub(super) const OPTIONS: [Text; 9] = [
    Text::Language,
    Text::Display,
    Text::Inactive,
    Text::Controller,
    Text::Size,
    Text::Sensitivity,
    Text::Mode,
    Text::FrameCap,
    Text::Exit,
];

const SIZES: [u8; 3] = [100, 115, 130];
const CAPS: [Option<u16>; 4] = [None, Some(30), Some(60), Some(120)];
const SPEEDS: [u8; 7] = [50, 75, 100, 125, 150, 175, 200];

fn step<T: PartialEq + Copy>(items: &[T], current: T, forward: bool) -> T {
    let pos = items.iter().position(|&v| v == current).unwrap_or(0);
    items[(pos + if forward { 1 } else { items.len() - 1 }) % items.len()]
}

impl Preferences {
    /// Apply a transition once. Releases do not undo a toggle.
    pub fn modifier(&self, active: bool, pressed: bool) -> bool {
        if self.toggle {
            active ^ pressed
        } else {
            pressed
        }
    }

    pub fn valid(&self) -> bool {
        let mut slots = self.pad;
        slots.sort_unstable();
        (self.language == "system" || Language::from_tag(&self.language).is_some())
            && SIZES.contains(&self.text_size)
            && SPEEDS.contains(&self.sensitivity)
            && CAPS.contains(&self.frame_cap)
            && slots
                .iter()
                .enumerate()
                .all(|(i, &slot)| i == slot as usize)
    }

    pub fn change(&mut self, option: Text, forward: bool) {
        match option {
            Text::Language => {
                let tags = std::array::from_fn::<_, { Language::ALL.len() + 1 }, _>(|i| {
                    if i == 0 {
                        "system"
                    } else {
                        Language::ALL[i - 1].tag()
                    }
                });
                self.language = step(&tags, self.language.as_str(), forward).to_owned()
            }
            Text::FrameCap => self.frame_cap = step(&CAPS, self.frame_cap, forward),
            Text::Mode => self.toggle = !self.toggle,
            Text::Display => self.borderless = !self.borderless,
            Text::Inactive => {
                self.background = step(
                    &[Background::Pause, Background::Continue, Background::Reduce],
                    self.background,
                    forward,
                )
            }
            Text::Controller => {
                self.controller = step(
                    &[
                        Controller::Auto,
                        Controller::Xbox,
                        Controller::DualSense,
                        Controller::SteamSony,
                    ],
                    self.controller,
                    forward,
                )
            }
            Text::Size => self.text_size = step(&SIZES, self.text_size, forward),
            Text::Sensitivity => self.sensitivity = step(&SPEEDS, self.sensitivity, forward),
            _ => {}
        }
    }
}
