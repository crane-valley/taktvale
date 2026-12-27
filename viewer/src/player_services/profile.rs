use super::{Bindings, preferences::Preferences};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use taktvale_windows::player::pad::Family;
use winit::keyboard::KeyCode::{self, *};

pub(super) const KEYS: &[(KeyCode, &str)] = &[
    (KeyA, "A"),
    (KeyB, "B"),
    (KeyC, "C"),
    (KeyD, "D"),
    (KeyE, "E"),
    (KeyF, "F"),
    (KeyG, "G"),
    (KeyH, "H"),
    (KeyI, "I"),
    (KeyJ, "J"),
    (KeyK, "K"),
    (KeyL, "L"),
    (KeyM, "M"),
    (KeyN, "N"),
    (KeyO, "O"),
    (KeyP, "P"),
    (KeyQ, "Q"),
    (KeyR, "R"),
    (KeyS, "S"),
    (KeyT, "T"),
    (KeyU, "U"),
    (KeyV, "V"),
    (KeyW, "W"),
    (KeyX, "X"),
    (KeyY, "Y"),
    (KeyZ, "Z"),
    (Space, "SPACE"),
    (Tab, "TAB"),
    (ShiftLeft, "L SHIFT"),
    (ShiftRight, "R SHIFT"),
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    volume: u8,
    bindings: Vec<(String, String)>,
    preferences: Option<Preferences>,
}

/// Each action has exactly one physical key, including currently unused letters.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Profile {
    pub volume: u8,
    pub preferences: Preferences,
    physical: [KeyCode; KEYS.len()],
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            volume: 50,
            preferences: Preferences::default(),
            physical: std::array::from_fn(|i| KEYS[i].0),
        }
    }
}

fn index(code: KeyCode) -> Option<usize> {
    KEYS.iter().position(|pair| pair.0 == code)
}

fn lookup(key: &str) -> Result<usize> {
    KEYS.iter()
        .position(|pair| pair.1 == key)
        .context("Unknown key in settings")
}

impl Profile {
    pub fn key(&self, physical: KeyCode) -> KeyCode {
        self.physical
            .iter()
            .position(|&k| k == physical)
            .map_or(physical, |i| KEYS[i].0)
    }

    pub fn label(&self, action: KeyCode) -> &'static str {
        index(action).map_or("", |i| KEYS[index(self.physical[i]).unwrap()].1)
    }

    pub fn bind(&mut self, action: KeyCode, key: KeyCode) -> bool {
        let (Some(a), Some(b)) = (index(action), index(self.key(key))) else {
            return false;
        };
        self.physical.swap(a, b);
        true
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let bindings = KEYS
            .iter()
            .filter_map(|&(code, label)| {
                let physical = self.label(code);
                (label != physical).then(|| (label.to_owned(), physical.to_owned()))
            })
            .collect();
        Ok(serde_json::to_vec_pretty(&Stored {
            version: 2,
            preferences: Some(self.preferences.clone()),
            volume: self.volume,
            bindings,
        })?)
    }

    fn decode(data: &[u8]) -> Result<Self> {
        let stored: Stored = serde_json::from_slice(data)?;
        ensure!(
            matches!(
                (stored.version, &stored.preferences),
                (1, None) | (2, Some(_))
            ) && stored.volume <= 100,
            "Unsupported settings"
        );
        let preferences = stored.preferences.unwrap_or_default();
        ensure!(preferences.valid(), "Invalid player preferences");
        let mut seen = [false; KEYS.len()];
        let mut profile = Self {
            volume: stored.volume,
            preferences,
            ..Self::default()
        };
        for (action, key) in stored.bindings {
            let i = lookup(&action)?;
            ensure!(!seen[i], "Repeated control");
            seen[i] = true;
            profile.physical[i] = KEYS[lookup(&key)?].0;
        }
        for (i, key) in profile.physical.iter().enumerate() {
            ensure!(
                !profile.physical[..i].contains(key),
                "Conflicting key assignments"
            );
        }
        Ok(profile)
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Legend<'a>(Option<&'a Profile>, Option<(Bindings, Family)>);

impl<'a> Legend<'a> {
    pub(super) fn pad(profile: &'a Profile, actions: Bindings, family: Family) -> Self {
        Self(Some(profile), Some((actions, family)))
    }

    pub fn choose<'s>(self, keyboard: &'s str, xbox: &'s str, sony: &'s str) -> &'s str {
        match self.1 {
            Some((_, Family::Xbox)) => xbox,
            Some((_, Family::DualSense)) => sony,
            None => keyboard,
        }
    }

    pub fn when_gamepad<'s>(self, keyboard: &'s str, pad: &'s str) -> &'s str {
        self.choose(keyboard, pad, pad)
    }

    pub fn key(self, token: &str) -> &str {
        let Some(profile) = self.0 else { return token };
        if let Some((actions, family)) = self.1 {
            match token {
                "F4" => return self.choose(token, "MENU", "OPTIONS"),
                "1-4" => return self.choose(token, "LT+PAD", "L2+PAD"),
                "." => return self.choose(token, "LT+RT", "L2+R2"),
                _ => {}
            }
            let key = if token == "SHIFT" {
                ShiftLeft
            } else if let Some((key, _)) = KEYS.iter().find(|k| k.1 == token) {
                *key
            } else {
                return token;
            };
            if let Some((_, _, slot)) = actions.iter().find(|a| a.0 == key) {
                return slot
                    .label(&profile.preferences, family)
                    .unwrap_or("L STICK");
            }
        }
        if token == "SHIFT" {
            return profile.label(ShiftLeft);
        }
        KEYS.iter()
            .find(|k| k.1 == token)
            .map_or(token, |&(key, _)| profile.label(key))
    }

    /// Only for action legends. Keep spacing and ordinary UI text intact.
    pub fn text(self, line: &str) -> std::borrow::Cow<'_, str> {
        if self.0.is_none() {
            return line.into();
        }
        let mut out = String::with_capacity(line.len());
        for (i, token) in line.split(' ').enumerate() {
            if i > 0 {
                out.push(' ')
            }
            if token == "WASD" && self.1.is_some() {
                out.push_str("L STICK");
            } else if token == "WASD" {
                let movement = ["W", "A", "S", "D"].map(|k| self.key(k));
                let sep = if movement.iter().any(|k| k.len() > 1) {
                    "/"
                } else {
                    ""
                };
                out.push_str(&movement.join(sep));
            } else {
                out.push_str(self.key(token));
            }
        }
        out.into()
    }
}

impl Profile {
    pub fn legend(&self) -> Legend<'_> {
        Legend(
            self.physical
                .iter()
                .zip(KEYS)
                .any(|(k, (action, _))| k != action)
                .then_some(self),
            None,
        )
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let info = match path.symlink_metadata() {
        Ok(info) => info,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(info.is_file(), "Expected a settings file");
    let mut data = vec![];
    fs::File::open(path)?.take(4097).read_to_end(&mut data)?;
    ensure!(data.len() <= 4096, "Settings too large");
    Ok(Some(data))
}

pub(super) struct LocalFile {
    path: PathBuf,
    before: Option<Vec<u8>>,
}

impl LocalFile {
    pub fn open(path: PathBuf) -> Result<(Self, Profile)> {
        let before = read(&path)?;
        let profile = before
            .as_deref()
            .map(Profile::decode)
            .transpose()?
            .unwrap_or_default();
        Ok((Self { path, before }, profile))
    }

    pub fn save(&mut self, profile: &Profile) -> Result<()> {
        let data = profile.encode()?;
        let parent = self.path.parent().context("No settings directory")?;
        fs::create_dir_all(parent)?;
        // The OS releases the lock on process death. Never lock the file
        // being replaced: two windows could then lock different generations.
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.path.with_extension("json.lock"))?;
        lock.try_lock()?;
        ensure!(
            read(&self.path)? == self.before,
            "Settings changed in a different window"
        );
        let temporary = self.path.with_extension("json.writing");
        if temporary.try_exists()? {
            ensure!(
                temporary.symlink_metadata()?.is_file(),
                "Invalid settings stage"
            );
            fs::remove_file(&temporary)?;
        }
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        let result = (|| -> Result<()> {
            file.write_all(&data)?;
            file.sync_all()?;
            drop(file);
            ensure!(
                read(&self.path)? == self.before,
                "Settings changed in a different window"
            );
            fs::rename(&temporary, &self.path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result?;
        self.before = Some(data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_keeps_volume_and_swaps_and_rejects_invalid_preferences() -> Result<()> {
        let mut p =
            Profile::decode(br#"{"version":1,"volume":35,"bindings":[["A","W"],["W","A"]]}"#)?;
        assert_eq!(p.volume, 35);
        assert_eq!(p.key(KeyA), KeyW);
        p.preferences.language = "pt-BR".into();
        p.preferences.borderless = true;
        p.preferences.pad.swap(0, 1);
        let v2 = p.encode()?;
        assert!(v2.len() < 4096);
        assert_eq!(Profile::decode(&v2)?, p);
        let saved: serde_json::Value = serde_json::from_slice(&v2)?;
        for (k, v) in [
            ("text_size", serde_json::json!(0)),
            ("sensitivity", serde_json::json!(230)),
            ("frame_cap", serde_json::json!(59)),
            ("language", serde_json::json!("missing")),
            ("background", serde_json::json!("runaway")),
            ("extra", serde_json::json!(false)),
        ] {
            let mut bad = saved.clone();
            bad["preferences"][k] = v;
            assert!(Profile::decode(&serde_json::to_vec(&bad)?).is_err());
        }
        let mut bad = saved.clone();
        bad["version"] = serde_json::json!(1);
        assert!(Profile::decode(&serde_json::to_vec(&bad)?).is_err());
        p.preferences.pad[1] = p.preferences.pad[0];
        assert!(Profile::decode(&p.encode()?).is_err());
        Ok(())
    }

    #[test]
    fn decoding_preserves_a_bijection_and_reserved_commands() -> Result<()> {
        let mut a = Profile::default();
        for &(key, _) in KEYS {
            assert!(a.bind(KeyW, key));
            assert_eq!(a.key(key), KeyW);
            assert!(!a.bind(key, Escape));
            assert!(!a.bind(F4, key));
            assert_eq!(a.key(Escape), Escape);
            assert_eq!(a.key(F4), F4);
            assert_eq!(Profile::decode(&a.encode()?)?, a);
        }
        for invalid in [
            r#"{"version":2,"volume":20,"bindings":[]}"#,
            r#"{"version":1,"volume":120,"bindings":[]}"#,
            r#"{"version":1,"volume":1,"bindings":[["A","Q"]]}"#,
            r#"{"version":1,"volume":1,"bindings":[["W","W"],["W","W"]]}"#,
            r#"{"version":1,"volume":1,"bindings":[["W","F4"]]}"#,
        ] {
            assert!(Profile::decode(invalid.as_bytes()).is_err());
        }
        Ok(())
    }

    #[test]
    fn legends_translate_controls_but_leave_words_and_spacing_intact() {
        let mut p = Profile::default();
        assert_eq!(
            p.legend().text("WASD  MOVE   TAB  PAUSE"),
            "WASD  MOVE   TAB  PAUSE"
        );
        p.bind(KeyE, KeyW);
        p.bind(KeyA, Tab);
        p.bind(KeyQ, ShiftLeft);
        assert_eq!(
            p.legend().text("WASD  MOVE   TAB  PAUSE"),
            "E/TAB/S/D  MOVE   A  PAUSE"
        );
        assert_eq!(
            p.legend().text("E  GATHER  SHIFT DODGE  ESC EXIT"),
            "W  GATHER  Q DODGE  ESC EXIT"
        );
    }

    #[test]
    fn a_crashed_writer_does_not_block_the_next_save() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("player-stage-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("test.json");
        let lock_path = path.with_extension("json.lock");
        let stage = path.with_extension("json.writing");
        let (mut first, mut p) = LocalFile::open(path.clone())?;
        first.save(&p)?;
        let lock = OpenOptions::new().read(true).write(true).open(&lock_path)?;
        lock.try_lock()?;
        fs::write(&stage, b"partial")?;
        p.volume = 70;
        assert!(first.save(&p).is_err());
        assert_eq!(fs::read(&stage)?, b"partial");
        assert_ne!(LocalFile::open(path.clone())?.1, p);
        drop(lock);
        first.save(&p)?;
        assert_eq!(LocalFile::open(path.clone())?.1, p);
        assert!(!stage.exists());
        fs::remove_file(lock_path)?;
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn another_player_window_cannot_overwrite_an_unseen_save() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("player-settings-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let path = dir.join("test.json");
        let (mut first, mut p) = LocalFile::open(path.clone())?;
        let (mut second, _) = LocalFile::open(path.clone())?;
        p.volume = 70;
        first.save(&p)?;
        p.volume = 30;
        first.save(&p)?;
        assert!(second.save(&Profile::default()).is_err());
        assert_eq!(LocalFile::open(path.clone())?.1, p);
        fs::write(&path, b"invalid")?;
        assert!(LocalFile::open(path.clone()).is_err());
        assert!(first.save(&p).is_err());
        assert_eq!(fs::read(&path)?, b"invalid");
        fs::remove_file(path.with_extension("json.lock"))?;
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
