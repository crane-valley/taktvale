//! Optional scenery anchored on collision props already present in each mission.
mod paint;
mod signal;
pub use signal::{Event as SignalEvent, Signal};
#[cfg(test)]
mod tests;
use crate::{
    journey::terrain_bounds,
    math::{Lens, V, Y},
    mesh::Mesh,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use taktvale_action::frontier::{Cell, Kind, Mission, PropKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Lighthouse,
    Windmill,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paint {
    #[default]
    Vermilion,
    Jade,
    Indigo,
    Ochre,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    pub id: String,
    pub land_seed: u32,
    pub at: Cell,
    pub form: Form,
    pub yaw_degrees: i16,
    #[serde(default)]
    pub paint: Paint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<Signal>,
}

impl Landmark {
    pub const MAX_BASE_VERTICES: usize = 16_000;
    pub fn height(&self) -> f32 {
        match self.form {
            Form::Lighthouse => 13.,
            Form::Windmill => 10.5,
        }
    }

    pub fn base(&self, m: &Mission) -> Option<V> {
        if self.land_seed != m.land.seed || !m.land.contains(self.at) {
            return None;
        }
        let den = m.land.landmark(Kind::Den);
        let offset = |i: usize| (i64::from(self.at[i]) - i64::from(den[i])) as f32;
        Some(V(
            offset(0),
            m.land.surface(self.at).height_cm as f32 * 0.01 - 1.05,
            offset(1),
        ))
    }

    pub fn inspect(&self, m: &Mission, lens: Lens) -> Option<Value> {
        let foot = self.base(m)?;
        let top = foot + Y * self.height();
        let glow = self.focal(foot);
        Some(json!({
            "id": self.id, "form": self.form, "at": self.at, "land_seed": self.land_seed,
            "shore_cm": m.land.surface(self.at).shore_cm,
            "base_m": foot.array(), "base_uv": lens.project(foot),
            "top_uv": lens.project(top),
            "focus_m": glow.array(), "focus_uv": lens.project(glow)
        }))
    }
    pub fn valid_id(id: &str) -> bool {
        (1..=28).contains(&id.len())
            && id.as_bytes()[0].is_ascii_lowercase()
            && id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    }

    pub fn check_all(marks: &[Self], expedition: bool) -> Result<()> {
        ensure!(
            marks.len() <= 16 && (expedition || marks.is_empty()),
            "Expected at most 16 landmarks on an expedition"
        );
        let mut ids = BTreeSet::new();
        let mut anchors = BTreeSet::new();
        for item in marks {
            ensure!(
                Self::valid_id(&item.id) && ids.insert(&item.id),
                "Expected unique landmark IDs"
            );
            ensure!(
                (-360..=360).contains(&item.yaw_degrees),
                "Invalid yaw for landmark {}",
                item.id
            );
            ensure!(
                item.signal.is_none_or(signal::Signal::valid),
                "Invalid signal timing for landmark {}",
                item.id
            );
            ensure!(
                anchors.insert((item.land_seed, item.at)),
                "More than one landmark at {}",
                item.id
            );
        }
        Ok(())
    }

    pub fn check_map(marks: &[Self], m: &Mission) -> Result<()> {
        let mut current = marks
            .iter()
            .filter(|l| l.land_seed == m.land.seed)
            .peekable();
        if current.peek().is_none() {
            return Ok(());
        }
        let [lo, hi] = terrain_bounds(m)?;
        for item in current {
            let mut matches = m.land.props.iter().filter(|prop| prop.at == item.at);
            ensure!(
                m.land.contains(item.at)
                    && matches.next().is_some_and(|p| p.kind == PropKind::Boulder)
                    && matches.next().is_none()
                    && (0..2).all(|i| (lo[i]..=hi[i]).contains(&item.at[i])),
                "Landmark {} needs one boulder inside the visible district at {:?} on seed {}",
                item.id,
                item.at,
                item.land_seed
            );
        }
        Ok(())
    }
}
