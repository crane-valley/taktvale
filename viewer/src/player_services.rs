//! Client settings. Only action transitions reach the game.
#[path = "player_services/effects.rs"]
mod effects;
#[path = "player_services/labels.rs"]
mod labels;
#[path = "player_services/overlay.rs"]
mod overlay;
#[path = "player_services/pad.rs"]
mod pad;
#[path = "player_services/panel.rs"]
mod panel;
#[path = "player_services/preferences.rs"]
mod preferences;
#[path = "player_services/profile.rs"]
mod profile;
#[path = "player_services/reader.rs"]
mod reader;
#[path = "player_services/strings.rs"]
mod strings;
#[cfg(test)]
#[path = "player_services/tests.rs"]
mod tests;

pub(crate) use effects::Cue;
use effects::Effects;
pub(crate) use pad::Slot;
use preferences::OPTIONS;
pub(crate) use profile::Legend;
use profile::{LocalFile, Profile};
use std::path::PathBuf;
pub(crate) use strings::Text;
use taktvale_windows::player::{
    Activity, Controllers, Inactive, Language, pad::Family, system_language,
};
use winit::{
    keyboard::KeyCode::{self, *},
    window::{Fullscreen, Window},
};

pub(crate) type Bindings = &'static [(KeyCode, Text, Slot)];

#[derive(Clone, Copy, PartialEq)]
enum Capture {
    Key,
    Pad,
}

pub(crate) struct Menu {
    actions: Bindings,
    profile: Profile,
    file: Option<LocalFile>,
    live: bool,
    sound: Effects,
    open: bool,
    row: usize,
    capture: Option<Capture>,
    status: Text,
    options: bool,
    system: Language,
    quit: bool,
    online: bool,
    held: Vec<KeyCode>,
    pad: pad::Pad,
    panel: panel::Panel,
    reader: reader::Reader,
    geometry: overlay::Geometry,
}

impl Menu {
    pub fn silent(actions: Bindings) -> Self {
        Self {
            actions,
            profile: Profile::default(),
            file: None,
            live: false,
            sound: Effects::default(),
            open: false,
            row: 0,
            capture: None,
            status: Text::Live,
            options: false,
            system: Language::English,
            online: false,
            quit: false,
            held: Vec::new(),
            pad: pad::Pad::default(),
            panel: panel::Panel::default(),
            reader: reader::Reader::default(),
            geometry: overlay::Geometry::default(),
        }
    }

    pub fn start(&mut self, filename: &str, online: bool) {
        self.live = true;
        self.online = online;
        let storefront = std::env::var("TAKTVALE_STEAM_LANGUAGE").ok();
        self.system = system_language(storefront.as_deref());
        self.pad.reader = Some(Controllers::open());
        let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let Some(dir) = dir.filter(|p| p.is_absolute()) else {
            self.status = Text::BadFile;
            return;
        };
        match LocalFile::open(dir.join("Taktvale").join("players").join(filename)) {
            Ok((file, profile)) => {
                self.profile = profile;
                self.file = Some(file);
            }
            Err(_) => self.status = Text::BadFile,
        }
    }

    pub fn cue(&mut self, cue: Cue) {
        if self.live && !self.open {
            self.sound.play(cue, self.profile.volume);
        }
    }

    pub fn language(&self) -> Language {
        Language::from_tag(&self.profile.preferences.language).unwrap_or(self.system)
    }
    fn family(&self) -> Family {
        self.profile.preferences.controller.prompts(self.pad.family)
    }
    pub fn mouse(&mut self) -> bool {
        std::mem::take(&mut self.pad.last_pad)
    }

    pub fn drag(&self, dragging: bool, pressed: bool) -> bool {
        self.profile.preferences.modifier(dragging, pressed)
    }
    pub fn sensitivity(&self) -> f32 {
        f32::from(self.profile.preferences.sensitivity) / 100.
    }
    pub fn legend(&self) -> Legend<'_> {
        if self.pad.last_pad {
            Legend::pad(&self.profile, self.actions, self.family())
        } else {
            self.profile.legend()
        }
    }

    pub fn visible(&self) -> bool {
        self.open
    }
    pub fn exiting(&self) -> bool {
        self.quit
    }

    pub fn activity(
        &self,
        focused: bool,
        visible: bool,
        suspended: bool,
        fps: Option<u16>,
    ) -> Activity {
        let prefs = &self.profile.preferences;
        let fps = fps.into_iter().chain(prefs.frame_cap).min();
        Inactive::from(prefs.background).activity(focused, visible, suspended, fps)
    }

    pub fn display(&self, window: &Window) {
        let full = self.profile.preferences.borderless;
        // Restoring the saved Win32 placement can show a deliberately hidden window.
        if window.fullscreen().is_some() != full
            && window.is_visible() != Some(false)
            && window.is_minimized() != Some(true)
        {
            window.set_fullscreen(full.then(|| Fullscreen::Borderless(window.current_monitor())));
        }
    }

    pub fn blur(&mut self) {
        self.held.clear();
        self.pad.reset();
        self.panel.pointer = None;
        if self.capture.take().is_some() || self.status == Text::Confirm {
            self.status = Text::Live;
        }
    }

    fn toggle(&mut self) {
        if self.capture.take().is_some() || self.status == Text::Confirm {
            self.status = Text::Live;
        }
        self.reader.close();
        self.open = !self.open;
        if !self.open {
            self.geometry = overlay::Geometry::default();
        }
        self.held.clear();
        self.pad.reset();
        self.panel.pointer = None;
    }

    /// Aggregate sources before dispatch, so releasing one input does not
    /// stop an action still held on the other.
    pub fn input(&mut self, key: KeyCode, pressed: bool) -> Option<KeyCode> {
        if pressed {
            self.pad.last_pad = false;
        }
        if key == F4 || self.open && key == Escape && self.reader.position.is_none() {
            if pressed {
                self.toggle()
            }
            return None;
        }
        if self.open {
            if pressed && self.capture != Some(Capture::Pad) {
                self.command(key, Capture::Key);
            }
            return None;
        }
        let action = self.profile.key(key);
        self.held.retain(|&k| k != action);
        if pressed {
            self.held.push(action)
        }
        (!self.pad.holds(action)).then_some(action)
    }

    fn command(&mut self, key: KeyCode, source: Capture) {
        if self.reader.position.is_some()
            || (key == F1
                && self.capture.is_none()
                && self.status != Text::Confirm
                && self.reader.available())
        {
            self.reader.input(key);
            return;
        }
        if key == Escape {
            self.toggle();
            return;
        }
        if self.capture == Some(Capture::Key) {
            if !self.profile.bind(self.actions[self.row - 1].0, key) {
                return;
            }
            self.capture = None;
            self.status = Text::Edited;
        } else {
            let confirmed = self.status == Text::Confirm && key == Enter;
            if self.status == Text::Confirm {
                self.status = Text::Live;
            }
            let rows = if self.options {
                OPTIONS.len()
            } else {
                self.actions.len() + 1
            };
            match key {
                Tab | PageUp | PageDown => {
                    self.options = !self.options;
                    self.row = 0;
                }
                ArrowDown => self.row = (self.row + 1) % rows,
                ArrowUp => self.row = (self.row + rows - 1) % rows,
                ArrowLeft | ArrowRight | Enter if self.options => {
                    let option = OPTIONS[self.row];
                    if option == Text::Exit {
                        if confirmed {
                            self.quit = true;
                        } else if key == Enter {
                            self.status = Text::Confirm;
                        }
                    } else {
                        self.profile.preferences.change(option, key != ArrowLeft);
                        self.status = Text::Edited;
                        if option == Text::Controller {
                            self.pad.reset();
                        }
                    }
                }
                ArrowLeft | ArrowRight => {
                    self.row = 0;
                    self.profile.volume = if key == ArrowLeft {
                        self.profile.volume.saturating_sub(10)
                    } else {
                        (self.profile.volume + 10).min(100)
                    };
                    self.status = Text::Edited;
                }
                Enter if self.row > 0 => {
                    if source == Capture::Pad && self.actions[self.row - 1].2.index().is_none() {
                        return;
                    }
                    self.capture = Some(source);
                    self.status = if source == Capture::Key {
                        Text::Rebind
                    } else {
                        Text::PadBind
                    };
                }
                Delete => {
                    self.profile = Profile::default();
                    self.pad.reset();
                    self.status = Text::Edited;
                }
                KeyS => {
                    self.status = if self
                        .file
                        .as_mut()
                        .is_some_and(|f| f.save(&self.profile).is_ok())
                    {
                        Text::Saved
                    } else {
                        Text::Failed
                    };
                }
                _ => return,
            }
        }
        if self.live {
            self.sound.play(Cue::Select, self.profile.volume);
        }
    }
}
