use super::{Emitter, Recipe, Shape, Trigger, valid_name};
use crate::forest_pack::fields::{Reader, Writer};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

const EVENTS: [Trigger; 9] = [
    Trigger::Fire,
    Trigger::Forge,
    Trigger::Hearth,
    Trigger::Brazier,
    Trigger::Steam,
    Trigger::Contact,
    Trigger::Crown,
    Trigger::Shell,
    Trigger::Body,
];
const SHAPES: [Shape; 4] = [Shape::Flame, Shape::Smoke, Shape::Spark, Shape::Glow];

impl Recipe {
    pub(crate) fn selected() -> bool {
        super::RECIPE.get().is_some()
    }

    pub(crate) fn install_cooked(self) -> Result<()> {
        ensure!(
            super::RECIPE.set(self).is_ok(),
            "Cooked sites supply their own effects"
        );
        Ok(())
    }

    pub(crate) fn write_cooked(&self, w: &mut Writer) -> Result<()> {
        w.byte(self.version);
        w.word(self.seed);
        w.byte(self.emitters.len().try_into()?);
        for (key, e) in &self.emitters {
            w.name(key)?;
            w.byte(
                EVENTS
                    .iter()
                    .position(|&v| v == e.event)
                    .context("Unknown event")? as u8,
            );
            w.byte(
                SHAPES
                    .iter()
                    .position(|&v| v == e.shape)
                    .context("Unknown shape")? as u8,
            );
            for v in [e.rate_hz, e.burst, e.lifetime_ticks[0], e.lifetime_ticks[1]] {
                w.word(v);
            }
            w.floats([
                e.radius_m,
                e.speed_mps[0],
                e.speed_mps[1],
                e.cone_deg,
                e.lift_mps2,
                e.drag_per_s,
                e.wind,
                e.swirl_m,
                e.size_m[0],
                e.size_m[1],
                e.stretch_s,
                e.gain,
                e.opacity,
            ]);
            // Keep hex case for the existing capture identity.
            for colour in &e.colours {
                w.name(colour)?;
            }
        }
        Ok(())
    }

    pub(crate) fn read_cooked(r: &mut Reader<'_>) -> Result<Self> {
        let version = r.count(1, 1)?;
        let seed = r.word()?;
        let mut emitters = BTreeMap::new();
        for _ in 0..r.count(0, 16)? {
            let key = r.name()?;
            ensure!(
                valid_name(&key) && emitters.last_key_value().is_none_or(|(k, _)| k < &key),
                "Invalid emitter order or name"
            );
            let event = *EVENTS
                .get(usize::from(r.byte()?))
                .context("Invalid event")?;
            let shape = *SHAPES
                .get(usize::from(r.byte()?))
                .context("Invalid shape")?;
            let rate_hz = r.word()?;
            let burst = r.word()?;
            let lifetime_ticks = [r.word()?, r.word()?];
            let [
                radius_m,
                low,
                high,
                cone_deg,
                lift_mps2,
                drag_per_s,
                wind,
                swirl_m,
                a,
                b,
                stretch_s,
                gain,
                opacity,
            ] = r.floats()?;
            let e = Emitter {
                event,
                shape,
                rate_hz,
                burst,
                lifetime_ticks,
                radius_m,
                speed_mps: [low, high],
                cone_deg,
                lift_mps2,
                drag_per_s,
                wind,
                swirl_m,
                size_m: [a, b],
                stretch_s,
                gain,
                opacity,
                colours: [r.name()?, r.name()?],
            };
            e.check().with_context(|| format!("Check emitter {key}"))?;
            emitters.insert(key, e);
        }
        Ok(Self {
            version,
            seed,
            emitters,
        })
    }
}
