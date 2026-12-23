//! Local presentation settings. The authoritative clock is always independent.
use crate::{math::V, wind::Weather};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::sync::OnceLock;

pub use crate::mesh::Lamp;

const LABELS: [&str; 3] = ["day", "dusk", "night"];
#[derive(Clone, Copy)]
pub struct Look {
    pub light: u8,
    pub lean: bool,
    pub clean: bool,
    pub debug: bool,
    pub wind: Weather,
    pub fps: Option<u16>,
    pub fill: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            light: 0,
            lean: false,
            clean: false,
            debug: false,
            wind: Weather::default(),
            fps: Some(60),
            fill: true,
        }
    }
}
static SETTINGS: OnceLock<Look> = OnceLock::new();
pub fn get() -> Look {
    SETTINGS.get().copied().unwrap_or_default()
}

pub fn configure(args: &[String]) -> Result<&[String]> {
    let (look, command) = Look::parse(args)?;
    SETTINGS
        .set(look)
        .map_err(|_| anyhow::anyhow!("Look already configured"))?;
    Ok(command)
}

impl Look {
    fn parse(mut args: &[String]) -> Result<(Self, &[String])> {
        let mut look = Self::default();
        loop {
            match args {
                [key, tail @ ..] if key == "--lean" => {
                    look.lean = true;
                    args = tail;
                }
                [key, tail @ ..] if key == "--clean" => {
                    look.clean = true;
                    args = tail;
                }
                [key, tail @ ..] if key == "--debug" => {
                    look.debug = true;
                    args = tail;
                }
                [key, value, tail @ ..] if key == "--wind" => {
                    look.wind = Weather::read(value)?;
                    args = tail;
                }
                [key, value, tail @ ..] if key == "--light" => {
                    let Some(index) = LABELS.iter().position(|p| p == value) else {
                        bail!("Choose day, dusk or night")
                    };
                    look.light = index as u8;
                    args = tail;
                }
                [key, value, tail @ ..] if key == "--fps" => {
                    look.fps = if value == "unlimited" {
                        None
                    } else {
                        let n = value.parse::<u16>()?;
                        ensure!((1..=240).contains(&n), "Choose 1 to 240 FPS or unlimited");
                        Some(n)
                    };
                    args = tail;
                }
                [] => bail!("{}", crate::project::USAGE),
                [cmd, ..] if cmd.starts_with("--") => bail!("Unknown or incomplete option {cmd}"),
                _ => return Ok((look, args)),
            }
        }
    }
    pub fn name(self) -> &'static str {
        LABELS[self.light as usize]
    }
    pub fn record(self) -> Value {
        json!({"light":self.name(),"quality":if self.lean{"lean"}else{"full"},"wind":self.wind,"hud":!self.clean,
        "samples":if self.lean{1}else{4},"shadow":self.shadow(),"lamp_shadow":self.lamp_side(),"fill":self.fill})
    }
    pub fn shadow(self) -> u32 {
        if self.lean { 1024 } else { 2048 }
    }
    pub fn lamp_side(self) -> u32 {
        if self.lean { 0 } else { 256 }
    }

    pub fn palette(self) -> [[f32; 3]; 4] {
        match self.light {
            1 => [
                [1.82, 0.84, 0.34],
                [0.28, 0.32, 0.52],
                [0.22, 0.108, 0.119],
                [0.944, 0.51, 0.33],
            ],
            2 => [
                [0.32, 0.43, 0.8],
                [0.095, 0.146, 0.269],
                [0.052, 0.061, 0.147],
                [0.09, 0.15, 0.32],
            ],
            _ => [
                [1.66, 1.44, 1.11],
                [0.47, 0.64, 0.88],
                [0.388, 0.297, 0.217],
                [0.55, 0.75, 0.94],
            ],
        }
    }

    pub fn sun(self) -> V {
        match self.light {
            1 => V(-0.64, 0.18, -0.83),
            2 => V(0.49, 0.64, -0.74),
            _ => V(-0.69, 0.83, -0.48),
        }
        .unit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_fps_and_light_do_not_consume_the_project() -> Result<()> {
        let args = [
            "--fps",
            "30",
            "--light",
            "dusk",
            "--lean",
            "demo",
            "--hearthstead",
        ]
        .map(String::from);
        let (look, tail) = Look::parse(&args)?;
        assert_eq!(tail, &args[5..]);
        assert_eq!(look.name(), "dusk");
        assert_eq!(look.fps, Some(30));
        assert!(look.lean);
        for input in ["0", "241", "-1", "NaN", "30.2"] {
            assert!(Look::parse(&["--fps", input, "play"].map(String::from)).is_err());
        }
        assert_eq!(
            Look::parse(&["--fps", "unlimited", "play"].map(String::from))?
                .0
                .fps,
            None
        );
        Ok(())
    }
}
