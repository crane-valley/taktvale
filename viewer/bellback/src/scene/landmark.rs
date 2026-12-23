//! Named shots may orbit a structure on one expedition map.
use super::{Camera, Focus, Landmark, Lens, Marks, Shot};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use taktvale_action::frontier::Mission;

#[cfg(test)]
mod tests;

// Keep camera values copyable on the playback path. Only the ID is authored.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Target {
    bytes: [u8; 28],
    seed: Option<u32>,
}

impl TryFrom<String> for Target {
    type Error = &'static str;
    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::from_id(&id)
    }
}

impl Target {
    pub(super) fn from_id(id: &str) -> Result<Self, &'static str> {
        if !Landmark::valid_id(id) {
            return Err("Invalid landmark focus ID");
        }
        let mut bytes = [0; 28];
        bytes[..id.len()].copy_from_slice(id.as_bytes());
        Ok(Self { bytes, seed: None })
    }
}

impl From<Target> for String {
    fn from(target: Target) -> Self {
        target.id().to_owned()
    }
}

impl Target {
    pub(super) fn id(&self) -> &str {
        std::str::from_utf8(&self.bytes)
            .expect("ASCII landmark ID")
            .trim_end_matches('\0')
    }

    fn find<'a>(&self, landmarks: &'a [Landmark]) -> Result<&'a Landmark> {
        landmarks
            .iter()
            .find(|l| l.id == self.id())
            .with_context(|| format!("Unknown landmark focus '{}'", self.id()))
    }
}

impl Shot {
    pub(super) fn bind(&mut self, landmarks: &[Landmark]) -> Result<()> {
        if let Focus::Landmark(ref mut target) = self.camera.focus {
            target.seed = Some(target.find(landmarks)?.land_seed);
        }
        Ok(())
    }

    pub fn on_map(&self, marks: &Marks) -> bool {
        match self.camera.focus {
            Focus::Landmark(target) => target.seed.is_some() && target.seed == marks.land_seed,
            _ => true,
        }
    }
}

impl Camera {
    pub fn mounted(
        self,
        mission: &Mission,
        landmarks: &[Landmark],
        size: [u32; 2],
    ) -> Result<Option<Lens>> {
        let Focus::Landmark(target) = self.focus else {
            return Ok(None);
        };
        let mark = target.find(landmarks)?;
        ensure!(
            mark.land_seed == mission.land.seed,
            "Landmark belongs to another map"
        );
        let base = mark.base(mission).context("Off-map landmark focus")?;
        Ok(Some(self.orbit(base, self.distance, size)))
    }
}
