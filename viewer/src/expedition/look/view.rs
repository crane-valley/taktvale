//! Preserve the source choices including the settings that follow the quality tier.
use super::*;
use crate::lighting::Bounce;
use serde::{Deserialize, Serialize};
use wind::Weather;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    version: u8,
    light: String,
    quality: String,
    hud: bool,
    gi: String,
    bounces: u8,
    gi_levels: u8,
    reflections: String,
    post: String,
    water: String,
    pub boulder: bool,
}
impl View {
    pub fn from_look(v: Look, boulder: bool) -> Self {
        Self {
            version: 1,
            light: ["day", "dusk", "night"][v.light as usize].into(),
            quality: if v.lean { "lean" } else { "full" }.into(),
            hud: !v.clean,
            gi: match v.gi {
                Some(Bounce::On) => "on",
                Some(Bounce::Off) => "off",
                Some(Bounce::Only) => "only",
                None => "auto",
            }
            .into(),
            bounces: v.bounces.unwrap_or_default(),
            gi_levels: v.levels.unwrap_or_default(),
            reflections: v.reflections.map_or("auto", |r| r.name()).into(),
            post: v.post.map_or("auto", |p| p.name()).into(),
            water: match v.planar {
                Some(true) => "planar",
                Some(false) => "field",
                None => "auto",
            }
            .into(),
            boulder,
        }
    }
    pub fn read(raw: &[u8]) -> Result<Self> {
        ensure!(
            raw.len() <= 4096 && raw.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
            "Expected a look object up to 4096 bytes"
        );
        let s: Self = serde_json::from_slice(raw)?;
        ensure!(s.version == 1, "Expected version 1 in look.json");
        Ok(s)
    }
    pub fn settings(&self, wind: Weather) -> Result<Look> {
        let mut args = vec![
            "--light".to_owned(),
            self.light.clone(),
            "--quality".into(),
            self.quality.clone(),
        ];
        if !self.hud {
            args.push("--clean".into());
        }
        for (name, value) in [
            ("--gi", &self.gi),
            ("--reflections", &self.reflections),
            ("--post", &self.post),
            ("--water", &self.water),
        ] {
            if value != "auto" {
                args.extend([name.into(), value.clone()]);
            }
        }
        for (name, n) in [("--bounces", self.bounces), ("--gi-levels", self.gi_levels)] {
            if n != 0 {
                args.extend([name.into(), n.to_string()]);
            }
        }
        let (mut settings, remaining) = Look::parse(&args)?;
        ensure!(remaining.is_empty(), "Unrecognized lighting settings");
        settings.wind = wind;
        Ok(settings)
    }
}
