use crate::{capture, math::V};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt, fs::File, io::Read, sync::OnceLock};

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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Shape {
    Flame,
    Smoke,
    Spark,
    Glow,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Emitter {
    pub event: Trigger,
    pub shape: Shape,
    pub rate_hz: u32,
    pub burst: u32,
    pub lifetime_ticks: [u32; 2],
    pub radius_m: f32,
    pub speed_mps: [f32; 2],
    pub cone_deg: f32,
    pub lift_mps2: f32,
    pub drag_per_s: f32,
    pub wind: f32,
    pub swirl_m: f32,
    pub size_m: [f32; 2],
    pub stretch_s: f32,
    pub colours: [String; 2],
    pub gain: f32,
    pub opacity: f32,
}

impl Emitter {
    fn check(&self) -> Result<()> {
        let [lo, hi] = self.lifetime_ticks;
        let max_life = if self.event.hit() {
            super::CONTACT_TICKS
        } else {
            240
        };
        ensure!(
            lo >= 1 && lo <= hi && hi <= max_life,
            "lifetime_ticks must be ordered in 1..={max_life}"
        );
        ensure!(
            self.rate_hz <= 256 && self.burst <= 128,
            "Limit rate_hz to 256 and burst to 128"
        );
        ensure!(
            !self.event.hit() || self.rate_hz == 0,
            "Use a burst for contact events"
        );
        let [min, max] = self.speed_mps;
        ensure!(
            min >= 0. && min <= max && max <= 32.,
            "speed_mps must be ordered in 0..=32"
        );
        for (name, x, lo, hi) in [
            ("radius_m", self.radius_m, 0., 3.),
            ("cone_deg", self.cone_deg, 0., 180.),
            ("lift_mps2", self.lift_mps2, -48., 48.),
            ("drag_per_s", self.drag_per_s, 0., 16.),
            ("wind", self.wind, 0., 2.),
            ("swirl_m", self.swirl_m, 0., 1.),
            ("size_m[0]", self.size_m[0], 0., 2.),
            ("size_m[1]", self.size_m[1], 0., 2.),
            ("stretch_s", self.stretch_s, 0., 0.15),
            ("gain", self.gain, 0., 16.),
            ("opacity", self.opacity, 0., 1.),
        ] {
            ensure!((lo..=hi).contains(&x), "{name} must be in {lo}..={hi}");
        }
        for c in &self.colours {
            ensure!(
                c.len() == 7
                    && c.starts_with('#')
                    && c.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
                "Use #rrggbb colours"
            );
        }
        Ok(())
    }
    pub fn colours(&self) -> [V; 2] {
        self.colours
            .each_ref()
            .map(|c| V::rgb(u32::from_str_radix(&c[1..], 16).expect("validated colour")))
    }
}

type Map = BTreeMap<String, Emitter>;
fn emitters<'de, D: de::Deserializer<'de>>(d: D) -> Result<Map, D::Error> {
    struct Names;
    impl<'a> de::Visitor<'a> for Names {
        type Value = Map;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            write!(f, "a map of named emitters")
        }
        fn visit_map<M: de::MapAccess<'a>>(self, mut map: M) -> Result<Map, M::Error> {
            let mut result = Map::new();
            while let Some((key, value)) = map.next_entry::<String, Emitter>()? {
                if result.contains_key(&key) {
                    return Err(de::Error::custom("Duplicate emitter name"));
                }
                if result.len() >= 16 {
                    return Err(de::Error::custom("Use at most 16 emitters"));
                }
                if key.len() > 32
                    || !key.starts_with(|c: char| c.is_ascii_lowercase())
                    || !key
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                {
                    return Err(de::Error::custom(
                        "Use an emitter name matching [a-z][a-z0-9_]{0,31}",
                    ));
                }
                result.insert(key, value);
            }
            Ok(result)
        }
    }
    d.deserialize_map(Names)
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    version: u8,
    pub seed: u32,
    #[serde(deserialize_with = "emitters")]
    pub emitters: Map,
}
pub const SAMPLE: &[u8] = include_bytes!("../../../effects/expedition.json");
static RECIPE: OnceLock<Recipe> = OnceLock::new();

pub fn get() -> &'static Recipe {
    RECIPE.get_or_init(|| Recipe::read(SAMPLE).expect("validated particle recipe"))
}

pub(crate) fn fallback(v: Recipe) {
    RECIPE.get_or_init(|| v);
}
pub fn select(name: &str) -> Result<()> {
    let v = Recipe::load(name)?;
    if RECIPE.set(v).is_err() {
        bail!("Use --effects only once");
    }
    Ok(())
}

impl Recipe {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 65536, "Effect recipe exceeds 64 KiB");
        let r: Self = serde_json::from_slice(bytes)?;
        let shape: Value = serde_json::from_slice(bytes)?;
        ensure!(
            shape["emitters"]
                .as_object()
                .is_some_and(|v| v.values().all(Value::is_object)),
            "Use named effect and emitter fields"
        );
        ensure!(r.version == 1, "Expected effect recipe version 1");
        for (name, e) in &r.emitters {
            e.check().with_context(|| format!("Check emitter {name}"))?;
        }
        Ok(r)
    }
    pub fn load(name: &str) -> Result<Self> {
        match name {
            "default" => Self::read(SAMPLE),
            "off" => Ok(Self {
                version: 1,
                seed: 0,
                emitters: Map::new(),
            }),
            path => {
                let mut buf = vec![];
                File::open(path)?.take(65537).read_to_end(&mut buf)?;
                Self::read(&buf)
            }
        }
    }
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).expect("finite particle recipe") + "\n"
    }
    pub fn summary(&self) -> Value {
        json!({"version":self.version,"emitters":self.emitters.len(),"sha256":capture::digest(self.text().as_bytes())})
    }
    pub fn edit(&self, name: &str, field: &str, raw: &str) -> Result<Self> {
        ensure!(raw.len() <= 1024, "Value exceeds one KiB");
        let mut v = serde_json::to_value(self)?;
        let e = v["emitters"].get_mut(name).context("Unknown emitter")?;
        *e.get_mut(field).context("Unknown emitter property")? = serde_json::from_str(raw)?;
        Self::read(&serde_json::to_vec(&v)?)
    }
    pub fn diff(&self, other: &Self) -> Value {
        let mut changes = vec![];
        if self.seed != other.seed {
            changes.push(json!({"field":"seed","before":self.seed,"after":other.seed}));
        }
        let names = |r: &Self| -> Value {
            serde_json::from_str::<Value>(&r.text()).unwrap()["emitters"].take()
        };
        let a = names(self);
        let b = names(other);
        for key in self.emitters.keys().chain(
            other
                .emitters
                .keys()
                .filter(|k| !self.emitters.contains_key(*k)),
        ) {
            let (old, new) = (&a[key], &b[key]);
            if old.is_null() || new.is_null() {
                changes.push(json!({"emitter":key,"before":old,"after":new}));
                continue;
            }
            for (f, v) in old.as_object().unwrap() {
                if v != &new[f] {
                    changes.push(json!({"emitter":key,"field":f,"before":v,"after":new[f]}));
                }
            }
        }
        json!({"changes":changes})
    }
}
