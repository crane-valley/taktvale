//! Explicit authoring and payload spaces for mesh and scene descriptions.
mod probe;
mod transform;

use crate::{Graph, Store, canonical_uuid, cook, object, store};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "&'static str")]
pub(crate) struct Axis(usize);

impl Axis {
    const NAMES: [&'static str; 6] = ["+x", "+y", "+z", "-x", "-y", "-z"];

    pub(crate) fn name(self) -> &'static str {
        Self::NAMES[self.0]
    }

    fn component(self) -> usize {
        self.0 % 3
    }

    fn sign(self) -> f64 {
        if self.0 < 3 { 1.0 } else { -1.0 }
    }

    fn unit(self) -> [f64; 3] {
        let mut v = [0.0; 3];
        v[self.component()] = self.sign();
        v
    }
}

impl TryFrom<String> for Axis {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::NAMES
            .iter()
            .position(|s| *s == value)
            .map(Self)
            .ok_or("Choose +x, +y, +z, -x, -y or -z")
    }
}

impl From<Axis> for &'static str {
    fn from(axis: Axis) -> Self {
        axis.name()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Frame {
    pub(crate) axes: [Axis; 3],
    pub(crate) front: Axis,
    pub(crate) metres_per_unit: [u32; 2],
    pub(crate) seconds_per_unit: [u32; 2],
}

fn rational([mut a, mut b]: [u32; 2]) -> Result<()> {
    ensure!(a != 0 && b != 0, "Expected a positive ratio");
    while b > 0 {
        (a, b) = (b, a % b);
    }
    ensure!(a == 1, "Reduce the ratio to lowest terms");
    Ok(())
}

impl Frame {
    fn validate(&self) -> Result<()> {
        let mut indices = self.axes.map(Axis::component);
        indices.sort_unstable();
        ensure!(indices == [0, 1, 2], "Axes must use x, y and z once each");
        ensure!(
            self.axes[1].component() != self.front.component(),
            "Front must be horizontal"
        );
        rational(self.metres_per_unit).context("metres_per_unit")?;
        rational(self.seconds_per_unit).context("seconds_per_unit")
    }

    fn basis(&self) -> [[f64; 3]; 3] {
        self.axes.map(Axis::unit)
    }

    fn scale(&self) -> f64 {
        let [n, d] = self.metres_per_unit;
        f64::from(n) / f64::from(d)
    }

    fn summary(&self) -> Value {
        let m = self.basis();
        json!({
            "to_engine_columns":transform::transpose(m),
            "metres_per_unit":self.metres_per_unit,
            "seconds_per_unit":self.seconds_per_unit,
            "front_in_engine":transform::mul(m, self.front.unit()),
            "reflected":transform::det(m)<0.0
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Convention {
    pub(crate) producer: String,
    pub(crate) exporter: String,
    #[serde(deserialize_with = "object")]
    pub(crate) authored: Frame,
    #[serde(deserialize_with = "object")]
    pub(crate) payload: Frame,
}

pub(crate) fn present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Convention>, D::Error> {
    object(deserializer).map(Some)
}

impl Convention {
    pub(crate) fn validate(&self) -> Result<()> {
        cook::token(&self.producer).context("producer")?;
        cook::token(&self.exporter).context("exporter")?;
        self.authored.validate().context("authored")?;
        self.payload.validate().context("payload")
    }
}

impl Graph {
    /// Inspect declared frames. Optionally validate a small evaluated rig from the local store.
    pub fn inspect_space(&self, id: &str, probe: Option<(&Store, [i64; 3])>) -> Result<Value> {
        canonical_uuid(id)?;
        let asset = self.docs.get(id).context("Missing asset")?;
        let space = asset
            .settings
            .space
            .as_ref()
            .context("A version 2 space is required")?;
        let mut out = json!({
            "ok": true, "version":1, "asset": id,
            "source": asset.source(), "space":space,
            "authored":space.authored.summary(), "payload":space.payload.summary(),
            "flip_v":asset.settings.flip_v.unwrap_or(false),
            "source_verified":false
        });
        if let Some((store, anchor)) = probe {
            store::disjoint(&self.root, store.root())?;
            let bytes =
                store.verified_range(asset.source(), 0, asset.source().bytes().try_into()?)?;
            out["sample"] = probe::inspect(
                &bytes,
                &space.payload,
                asset.settings.flip_v.unwrap_or(false),
                anchor,
            )?;
            out["source_verified"] = json!(true);
        }
        Ok(out)
    }
}
