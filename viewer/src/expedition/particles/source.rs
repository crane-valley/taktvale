use crate::math::{V, Y};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Fire,
    Forge,
    Hearth,
    Brazier,
    Steam,
    Contact,
    Crown,
    Shell,
    Body,
}
impl Trigger {
    pub fn hit(self) -> bool {
        matches!(self, Self::Contact | Self::Crown | Self::Shell | Self::Body)
    }
    pub fn accepts(self, event: Self) -> bool {
        self == event
            || self == Self::Fire && matches!(event, Self::Forge | Self::Hearth | Self::Brazier)
            || self == Self::Contact && event.hit()
    }
}

pub const CONTACT_TICKS: u32 = 35;

#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub at: V,
    pub scale: f32,
    pub kind: Trigger,
    pub axis: V,
    pub key: u32,
    pub elapsed: u32,
}
impl Source {
    pub fn fire(at: V, scale: f32, kind: Trigger, key: u32, elapsed: u32) -> Self {
        Self {
            at,
            scale,
            kind,
            key,
            elapsed,
            axis: Y,
        }
    }
}
