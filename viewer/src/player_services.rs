//! Local player settings. Only translated controls reach a game.
#[path = "player_services/effects.rs"]
mod effects;
#[path = "player_services/profile.rs"]
mod profile;

pub(crate) use effects::Cue;
use effects::Effects;
pub(crate) use profile::Legend;
use profile::{LocalFile, Profile};
use std::path::PathBuf;
use winit::keyboard::KeyCode::{self, *};

pub(crate) type Bindings = &'static [(KeyCode, &'static str)];

pub(crate) struct Menu {
    actions: Bindings,
    profile: Profile,
    file: Option<LocalFile>,
    live: bool,
    sound: Effects,
    open: bool,
    row: usize,
    capture: bool,
    status: &'static str,
}

pub(crate) trait Canvas {
    fn fill(&mut self, rect: [f32; 4], colour: u32, alpha: f32);
    fn label(&mut self, x: f32, y: f32, height: f32, text: &str, colour: u32);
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
            capture: false,
            status: "",
        }
    }

    pub fn start(&mut self, filename: &str) {
        self.live = true;
        let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let Some(dir) = dir.filter(|p| p.is_absolute()) else {
            self.status = "LOCAL SETTINGS UNAVAILABLE";
            return;
        };
        match LocalFile::open(dir.join("Taktvale").join("players").join(filename)) {
            Ok((file, profile)) => {
                self.profile = profile;
                self.file = Some(file);
            }
            Err(_) => self.status = "CHECK SETTINGS FILE    DEFAULTS IN USE",
        }
    }

    pub fn cue(&mut self, cue: Cue) {
        if self.live && !self.open {
            self.sound.play(cue, self.profile.volume);
        }
    }

    pub fn legend(&self) -> Legend<'_> {
        self.profile.legend()
    }

    pub fn visible(&self) -> bool {
        self.open
    }

    /// Consumed keys return None. Callers clear previous movement on entry.
    pub fn input(&mut self, key: KeyCode, pressed: bool) -> Option<KeyCode> {
        if key == F4 || self.open && key == Escape {
            if pressed {
                if self.capture {
                    self.capture = false;
                    self.status = "BINDING CANCELLED";
                }
                self.open = !self.open;
            }
            return None;
        }
        if !self.open {
            return Some(self.profile.key(key));
        }
        if !pressed {
            return None;
        }
        let rows = self.actions.len() + 1;
        if self.capture {
            if !self.profile.bind(self.actions[self.row - 1].0, key) {
                self.status = "USE A LETTER  SPACE  TAB  OR SHIFT";
                return None;
            }
            self.capture = false;
            self.status = "KEYS SWAPPED";
        } else {
            match key {
                ArrowDown => self.row = (self.row + 1) % rows,
                ArrowUp => self.row = (self.row + rows - 1) % rows,
                ArrowLeft | ArrowRight => {
                    self.row = 0;
                    self.profile.volume = if key == ArrowLeft {
                        self.profile.volume.saturating_sub(10)
                    } else {
                        (self.profile.volume + 10).min(100)
                    };
                    self.status = "VOLUME CHANGED";
                }
                Enter if self.row > 0 => {
                    self.capture = true;
                    self.status = "PRESS A NEW KEY TO SWAP";
                }
                Delete => {
                    self.profile = Profile::default();
                    self.status = "DEFAULTS RESTORED";
                }
                KeyS => {
                    self.status = if self
                        .file
                        .as_mut()
                        .is_some_and(|f| f.save(&self.profile).is_ok())
                    {
                        "SAVED ON THIS PC"
                    } else {
                        "NOT SAVED    CHECK LOCAL SETTINGS"
                    };
                }
                _ => return None,
            }
        }
        if self.live {
            self.sound.play(Cue::Select, self.profile.volume);
        }
        None
    }

    pub fn draw(&self, canvas: &mut impl Canvas) {
        if !self.open {
            return;
        }
        const GOLD: u32 = 0xffc16c;
        const MINT: u32 = 0x9be4d1;
        const TEXT: u32 = 0xfff5db;
        const MUTED: u32 = 0xb4cbd3;
        canvas.fill([316., 55., 648., 610.], 0x0b1823, 0.98);
        canvas.fill([316., 55., 648., 4.], GOLD, 1.);
        canvas.label(357., 85., 22., "PLAYER SETTINGS", TEXT);
        canvas.label(816., 91., 14., "F4 CLOSE", MINT);
        canvas.label(
            358.,
            146.,
            15.,
            "EFFECTS",
            if self.row == 0 { GOLD } else { TEXT },
        );
        canvas.fill([504., 149., 287., 9.], 0x334654, 1.);
        if self.profile.volume > 0 {
            canvas.fill(
                [504., 149., 2.87 * self.profile.volume as f32, 9.],
                MINT,
                1.,
            );
        }
        let volume = if self.profile.volume == 0 {
            "MUTED".to_owned()
        } else if self.sound.unavailable() {
            "OFFLINE".to_owned()
        } else {
            self.profile.volume.to_string()
        };
        canvas.label(818., 146., 15., &volume, TEXT);
        let action = if self.row > 0 && self.actions.len() > 7 {
            format!("ACTION   {} / {}", self.row, self.actions.len())
        } else {
            "ACTION".to_owned()
        };
        canvas.label(358., 185., 12., &action, MUTED);
        canvas.label(660., 185., 12., "DEFAULT", MUTED);
        canvas.label(813., 185., 12., "CURRENT", MUTED);
        let start = self
            .row
            .saturating_sub(4)
            .min(self.actions.len().saturating_sub(7));
        for (i, &(code, name)) in self.actions.iter().enumerate().skip(start).take(7) {
            let y = 223. + (i - start) as f32 * 42.;
            let selected = self.row == i + 1;
            if selected {
                canvas.fill([347., y - 10., 578., 34.], 0x294551, 1.);
                canvas.fill([344., y - 10., 3., 34.], GOLD, 1.);
            }
            canvas.label(358., y, 14., name, if selected { GOLD } else { TEXT });
            canvas.label(660., y, 14., Profile::default().label(code), MUTED);
            canvas.label(
                813.,
                y,
                14.,
                if self.capture && selected {
                    "..."
                } else {
                    self.profile.label(code)
                },
                MINT,
            );
        }
        canvas.fill([356., 516., 568., 1.], 0x344957, 1.);
        canvas.label(
            358.,
            538.,
            13.,
            "UP DOWN  SELECT    LEFT RIGHT  VOLUME",
            MUTED,
        );
        canvas.label(
            358.,
            566.,
            13.,
            "ENTER  BIND    DEL  RESET    S  SAVE",
            TEXT,
        );
        canvas.label(
            358.,
            611.,
            13.,
            if self.status.is_empty() {
                "SESSION CONTINUES DURING SETUP"
            } else {
                self.status
            },
            GOLD,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_captures_releases_and_preserves_an_escape_route() {
        let mut m = Menu::silent(&[(KeyW, "NORTH"), (KeyE, "USE")]);
        for key in [F4, ArrowDown, Enter, F3, KeyE] {
            assert_eq!(m.input(key, true), None);
            assert_eq!(m.input(key, false), None);
        }
        assert_eq!(m.input(Escape, true), None);
        assert_eq!(m.input(Escape, true), Some(Escape));
        assert_eq!(m.input(KeyE, true), Some(KeyW));
        assert_eq!(m.input(KeyW, false), Some(KeyE));
        for key in [F4, Delete, F4] {
            m.input(key, true);
        }
        assert_eq!(m.input(KeyE, true), Some(KeyE));
    }
}
