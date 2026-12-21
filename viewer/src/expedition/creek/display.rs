use crate::{look, shell::Playback};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    version: u8,
    fps: serde_json::Value,
}

#[derive(Clone, Copy)]
pub struct Display {
    pub fps: Option<u16>,
    pub size: Option<[u32; 2]>,
    pub profile: Option<crate::gpu::timing::Request>,
    pub fullscreen: bool,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            fps: Some(60),
            size: None,
            profile: None,
            fullscreen: false,
        }
    }
}
impl Display {
    pub fn value(v: &str) -> Result<Self> {
        let fps = if v == "unlimited" {
            None
        } else {
            ensure!(
                !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()),
                "Choose an integer frame limit or unlimited"
            );
            let n = v.parse::<u16>()?;
            ensure!(
                (1..=1000).contains(&n),
                "Choose 1 through 1000 frames per second or unlimited"
            );
            Some(n)
        };
        Ok(Self {
            fps,
            ..Default::default()
        })
    }
    fn decode(bytes: &[u8]) -> Result<Self> {
        let s: Settings = serde_json::from_slice(bytes)?;
        ensure!(s.version == 1, "Unknown display settings version");
        match s.fps.as_str() {
            Some("unlimited") => Self::value("unlimited"),
            _ => Self::value(&s.fps.to_string()),
        }
    }
    pub fn read(path: &str) -> Result<Self> {
        Self::decode(&look::read_regular(Path::new(path), 1024)?)
    }
    pub fn state(&self, paused: bool) -> Playback {
        Playback {
            fps: self.fps,
            paused,
        }
    }
    pub fn cycle(&mut self) {
        self.fps = match self.fps {
            Some(30) => Some(60),
            Some(60) => Some(90),
            Some(90) => Some(120),
            Some(120) => Some(144),
            Some(144) => None,
            _ => Some(30),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_settings_are_bounded_and_independent_of_the_scene() {
        assert_eq!(Display::default().fps, Some(60));
        for v in ["-60", "0", "1001", "NaN", "5.1", "infinite", "", "+2"] {
            assert!(Display::value(v).is_err());
        }
        for json in [
            r#"{"version":1,"fps":"60"}"#,
            r#"{"version":2,"fps":60}"#,
            r#"{"version":1,"fps":0}"#,
            r#"{"version":1,"fps":60,"seed":2}"#,
            r#"{"version":1,"fps":30,"fps":144}"#,
        ] {
            assert!(Display::decode(json.as_bytes()).is_err());
        }
        let mut d = Display::decode(br#"{"version":1,"fps":"unlimited"}"#).unwrap();
        assert_eq!(d.fps, None);
        for rate in [Some(30), Some(60), Some(90), Some(120), Some(144), None] {
            d.cycle();
            assert_eq!(d.state(true).fps, rate);
        }
        assert_eq!(
            Display::decode(br#"{"version":1,"fps":72}"#).unwrap().fps,
            Some(72)
        );
    }
}
