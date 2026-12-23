use crate::math::{Lens, V, Y};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub const WALK_RADIUS: f32 = 16.;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub version: u32,
    pub seed: u32,
    pub sky: Sky,
    pub creek: Stream,
    pub forest: Forest,
    pub camp: Camp,
    #[serde(deserialize_with = "unique")]
    pub landmarks: BTreeMap<String, Prop>,
    #[serde(deserialize_with = "unique")]
    pub cameras: BTreeMap<String, Shot>,
    pub walk: Vec<Stop>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sky {
    pub probe: String,
    pub sun_degrees: [f32; 2],
    pub sun_power: f32,
    pub sky_power: f32,
    pub haze: f32,
    pub exposure: f32,
    pub leaf_transmission: f32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stream {
    pub width: f32,
    pub ripple: f32,
    pub flow: f32,
    pub absorption: f32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forest {
    pub fir: f32,
    pub undergrowth: f32,
    pub moss: f32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camp {
    pub position: [f32; 2],
    pub yaw: f32,
    pub flame: f32,
    pub lantern: f32,
    pub canvas: [f32; 3],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    pub model: String,
    pub position: [f32; 2],
    pub yaw: f32,
    pub scale: f32,
    pub offset: f32,
    pub roll: f32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub eye: [f32; 3],
    pub aim: [f32; 3],
    pub focal: f32,
    #[serde(default)]
    pub aperture_mm: f32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    pub tick: u32,
    pub position: [f32; 2],
    pub height: f32,
    pub aim: [f32; 3],
}

// Duplicate names would silently discard one camera or landmark in a normal map.
fn unique<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, T>, D::Error> {
    struct Named<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Named<T> {
        type Value = BTreeMap<String, T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("unique named objects")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut out = BTreeMap::new();
            while let Some((name, value)) = map.next_entry::<String, T>()? {
                if out.insert(name, value).is_some() {
                    return Err(serde::de::Error::custom("Duplicate scene identifier"));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Named(std::marker::PhantomData))
}

pub const DEFAULT: &str = include_str!("../../../scenes/fir-creek.json");

pub fn vec3([x, y, z]: [f32; 3]) -> V {
    V(x, y, z)
}
fn filename(k: &str) -> bool {
    !matches!(k, "walk" | "prn" | "aux" | "con" | "nul")
        && !(k.len() == 4
            && (k.starts_with("com") || k.starts_with("lpt"))
            && k.as_bytes()[3].is_ascii_digit())
}
fn id(k: &str) -> bool {
    (1..=40).contains(&k.len())
        && k.as_bytes()[0].is_ascii_lowercase()
        && k.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
impl Shot {
    pub fn focus(self) -> [f32; 2] {
        [(vec3(self.aim) - vec3(self.eye)).length(), self.aperture_mm]
    }
    pub fn lens(self, aspect: f32) -> Result<Lens> {
        let eye = vec3(self.eye);
        let forward = (vec3(self.aim) - eye).unit();
        let right = forward.cross(Y).unit();
        ensure!(
            right.length() > 0.99 && forward.1.abs() < 0.999,
            "Camera needs a horizontal direction"
        );
        Ok(Lens {
            eye,
            forward,
            right,
            up: right.cross(forward).unit(),
            aspect,
            focal: self.focal,
        })
    }
}

impl Scene {
    pub fn read(path: Option<&Path>) -> Result<Self> {
        match path {
            None => Self::decode(DEFAULT.as_bytes()),
            Some(p) => Self::decode(&crate::look::read_regular(p, 65536)?),
        }
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 65536, "Scene exceeds 64 KiB");
        let scene: Self = serde_json::from_slice(bytes)?;
        let root: Value = serde_json::from_slice(bytes)?;
        ensure!(
            root.is_object()
                && ["sky", "creek", "forest", "camp"]
                    .iter()
                    .all(|k| root[k].is_object())
                && ["cameras", "landmarks"].iter().all(|k| root[k]
                    .as_object()
                    .is_some_and(|m| m.values().all(Value::is_object)))
                && root["walk"]
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_object)),
            "Use named scene fields"
        );
        scene.validate()?;
        Ok(scene)
    }
    pub fn validate(&self) -> Result<()> {
        self.validate_values()?;
        ensure!(
            self.text()?.len() <= 65536,
            "Formatted scene exceeds 64 KiB"
        );
        Ok(())
    }
    pub(super) fn validate_values(&self) -> Result<()> {
        let world = |a: [f32; 2], r: f32| a.iter().all(|v| v.abs() <= r);
        let aim = |a: [f32; 3]| a.iter().all(|v| v.abs() <= 64.);
        ensure!(self.version == 1, "Expected Fir Creek scene version 1");
        let s = &self.sky;
        ensure!(
            matches!(s.probe.as_str(), "monks_forest" | "mossy_forest")
                && s.sun_degrees[0].abs() <= 360.
                && (5.0..=85.).contains(&s.sun_degrees[1])
                && (0.0..=18.).contains(&s.sun_power)
                && (0.05..=4.).contains(&s.sky_power)
                && (0.0..=0.15).contains(&s.haze)
                && (0.02..=5.).contains(&s.exposure)
                && (0.0..=1.5).contains(&s.leaf_transmission),
            "Invalid sky"
        );
        let stream = self.creek;
        ensure!(
            (0.65..=2.6).contains(&stream.width)
                && (0.0..=3.).contains(&stream.ripple)
                && (0.0..=4.).contains(&stream.flow)
                && (0.05..=6.).contains(&stream.absorption),
            "Invalid stream"
        );
        let c = self.camp;
        ensure!(
            world(c.position, 12.)
                && c.yaw.abs() <= 360.
                && c.canvas.iter().all(|k| (0.0..=1.).contains(k))
                && (0.0..=2.).contains(&c.flame)
                && (0.0..=4.).contains(&c.lantern),
            "Invalid camp"
        );
        ensure!(
            [self.forest.fir, self.forest.undergrowth, self.forest.moss]
                .iter()
                .all(|v| (0.0..=1.6).contains(v)),
            "Invalid plant density"
        );
        ensure!(
            self.landmarks.len() <= 96 && (1..=24).contains(&self.cameras.len()),
            "Too many landmarks or invalid camera count"
        );
        for (key, p) in &self.landmarks {
            ensure!(
                id(key)
                    && id(&p.model)
                    && world(p.position, 40.)
                    && p.yaw.abs() <= 360.
                    && p.roll.abs() <= 90.
                    && p.offset.abs() <= 12.
                    && (0.02..=3.).contains(&p.scale),
                "Invalid landmark {key}"
            );
        }
        for (name, shot) in &self.cameras {
            ensure!(
                id(name)
                    && filename(name)
                    && aim(shot.aim)
                    && world([shot.eye[0], shot.eye[2]], 24.)
                    && (0.12..=22.).contains(&shot.eye[1])
                    && (0.75..=5.).contains(&shot.focal)
                    && (0.0..=60.).contains(&shot.aperture_mm),
                "Invalid camera {name}"
            );
            shot.lens(1.)?;
        }
        ensure!(
            (2..=64).contains(&self.walk.len())
                && self.walk[0].tick == 0
                && self.end() <= 18000
                && self.walk.windows(2).all(|pair| pair[1].tick > pair[0].tick),
            "Expected increasing walk ticks from zero"
        );
        for stop in &self.walk {
            ensure!(
                world(stop.position, WALK_RADIUS)
                    && (0.35..=2.).contains(&stop.height)
                    && aim(stop.aim),
                "Invalid walk stop"
            );
        }
        let ground = super::ground::Ground::new(self);
        for tick in 0..=self.end() {
            super::trail::route(self, ground, tick)
                .lens(1.)
                .with_context(|| format!("Invalid walk at tick {tick}"))?;
        }
        Ok(())
    }
    pub fn changes(&self, next: &Self) -> Result<Vec<Value>> {
        let mut changes = vec![];
        crate::look::changes(
            &serde_json::from_str(&self.text()?)?,
            &serde_json::from_str(&next.text()?)?,
            "",
            &mut changes,
        );
        Ok(changes)
    }
    pub fn summary(&self) -> Result<Value> {
        Ok(
            json!({"scene":"fir-creek","version":self.version,"end":self.end(),"landmarks":self.landmarks.len(),
            "cameras":self.cameras.keys().collect::<Vec<_>>(),"scene_sha256":self.digest()?}),
        )
    }
    pub fn digest(&self) -> Result<String> {
        Ok(crate::capture::digest(self.text()?.as_bytes()))
    }
    pub fn text(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }
    pub fn end(&self) -> u32 {
        self.walk.last().unwrap().tick
    }
    pub fn edit(&self, key: &str, value: &str) -> Result<Self> {
        ensure!(
            key.len() <= 256 && value.len() <= 2048 && key.starts_with('/'),
            "Expected a field path and JSON value"
        );
        let mut v = serde_json::to_value(self)?;
        let next: serde_json::Value = serde_json::from_str(value)?;
        if let Some((group, name)) = key[1..].split_once('/')
            && matches!(group, "cameras" | "landmarks")
            && id(name)
        {
            ensure!(next.is_object(), "Use a named object");
            v[group][name] = next;
        } else {
            let slot = v.pointer_mut(key).context("Unknown scene field")?;
            ensure!(
                !slot.is_object() && !next.is_object(),
                "Change a field or array"
            );
            *slot = next;
        }
        Self::decode(&serde_json::to_vec(&v)?)
    }
}
