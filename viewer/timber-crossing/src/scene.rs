use crate::{
    performance::Picture,
    session::{Session, centre, metres},
    vector::{V, Y},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::space3::Point;

pub const DEFAULT: &str = include_str!("../scene.json");

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Title([u8; 16]);
impl TryFrom<String> for Title {
    type Error = &'static str;
    fn try_from(text: String) -> std::result::Result<Self, Self::Error> {
        if text.is_empty()
            || text.len() > 16
            || text.trim() != text
            || !text
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" -+./".contains(&c))
        {
            return Err(
                "Choose 1 to 16 ASCII letters, digits, spaces or -+./ without surrounding spaces",
            );
        }
        let mut bytes = [0; 16];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Ok(Self(bytes))
    }
}
impl From<Title> for String {
    fn from(title: Title) -> Self {
        title.as_str().to_owned()
    }
}
impl Title {
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0)
            .expect("ASCII scene title")
            .trim_end_matches('\0')
    }
}
impl Default for Title {
    fn default() -> Self {
        Self(*b"Timber Crossing\0")
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Focus {
    Camp,
    Fox,
    Shelter,
    Hearth,
    Depot,
    Tree,
    Seat1,
    Seat2,
    Seat3,
    Seat4,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub focus: Focus,
    pub target_offset: [f32; 3],
    pub azimuth: f32,
    pub elevation: f32,
    pub distance: f32,
    pub vertical_fov: f32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub sun_direction: [f32; 3],
    pub sunlight: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub mist: [f32; 3],
    pub density: f32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub version: u32,
    #[serde(default)]
    pub title: Title,
    #[serde(default)]
    pub firebreak: f32,
    pub camera: Camera,
    pub lighting: Light,
    pub forest_seed: u32,
    pub shadow_size: u32,
    #[serde(default)]
    pub lamp_shadow_size: u32,
    #[serde(default = "single_sample")]
    pub samples: u8,
    pub size: [u32; 2],
    pub fps: u16,
    pub turns_per_second: u16,
    pub overlay: bool,
    pub path: bool,
}

fn single_sample() -> u8 {
    1
}

fn triple([x, y, z]: [f32; 3]) -> V {
    V(x, y, z)
}
pub fn origin(game: &Session<'_>) -> Point {
    let [x, _, z] = centre(game.world.log);
    [x, 0, z]
}

impl Camera {
    pub fn validate_target(&self, mission: &taktvale_action::crossing::Mission) -> Result<()> {
        ensure!(
            self.focus != Focus::Hearth || mission.survival().is_some(),
            "Hearth focus requires survival rules"
        );
        ensure!(
            self.focus != Focus::Depot || mission.hauling().is_some(),
            "Depot focus requires hauling rules"
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        let c = self;
        ensure!(
            (2.0..=110.).contains(&c.distance)
                && (12.0..=85.).contains(&c.elevation)
                && (-360.0..=360.).contains(&c.azimuth)
                && (15.0..=80.).contains(&c.vertical_fov)
                && c.target_offset.iter().all(|v| v.abs() <= 80.),
            "Invalid camera settings"
        );
        Ok(())
    }
}

pub fn validate_samples(samples: u8) -> Result<()> {
    ensure!(matches!(samples, 1 | 4), "Choose 1 or 4 samples");
    Ok(())
}

impl Scene {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 16384, "Scene is larger than 16 KiB");
        let raw: Value = serde_json::from_slice(bytes)?;
        for part in ["camera", "lighting"] {
            ensure!(raw[part].is_object(), "Expected a named {part} object");
        }
        let scene: Self = serde_json::from_slice(bytes)?;
        validate_samples(scene.samples)?;
        scene.camera.validate()?;
        let l = scene.lighting;
        ensure!(scene.version == 1, "Unsupported scene version");
        ensure!(
            (0.0..=3.0).contains(&scene.firebreak),
            "Firebreak radius outside 0 to 3 metres"
        );
        ensure!(
            (320..=4096).contains(&scene.size[0])
                && (180..=4096).contains(&scene.size[1])
                && (1..=120).contains(&scene.fps)
                && (1..=120).contains(&scene.turns_per_second)
                && matches!(scene.shadow_size, 512 | 1024 | 2048)
                && matches!(scene.lamp_shadow_size, 0 | 128 | 256 | 512),
            "Invalid output, playback rate or shadow size"
        );
        let sun = triple(l.sun_direction);
        ensure!(
            sun.length().is_finite()
                && sun.length() >= 0.01
                && sun.unit().1 >= 0.08
                && (0.0..=0.1).contains(&l.density),
            "Invalid sun or mist"
        );
        for rgb in [l.sky, l.ground, l.sunlight, l.mist] {
            ensure!(
                rgb.into_iter().all(|c| (0.0..=4.).contains(&c)),
                "Expected linear RGB in 0..4"
            );
        }
        ensure!(
            l.mist.into_iter().all(|c| c <= 1.),
            "Mist is also the background and must be in 0..1"
        );
        Ok(scene)
    }

    pub fn lens(&self, game: &Session<'_>, size: [u32; 2]) -> Lens {
        self.lens_at(game, size, &Picture::new(game))
    }

    pub fn lens_at(&self, game: &Session<'_>, size: [u32; 2], picture: &Picture) -> Lens {
        let world = &game.world;
        let centre_object = |s| {
            let [x, _, z] = centre(s);
            [x, 0, z]
        };
        let local = |p| metres(p, origin(game));
        let anchor = match self.camera.focus {
            Focus::Camp => V::default(),
            Focus::Fox => picture.fox,
            Focus::Shelter => local(centre_object(world.shelter)),
            Focus::Tree => local(centre_object(world.tree)),
            Focus::Hearth => world.survival.map_or_else(V::default, |r| local(r.hearth)),
            Focus::Depot => world.hauling.map_or_else(V::default, |r| local(r.depot)),
            Focus::Seat1 => picture.feet[0],
            Focus::Seat2 => picture.feet[1],
            Focus::Seat3 => picture.feet[2],
            Focus::Seat4 => picture.feet[3],
        };
        let target = anchor + triple(self.camera.target_offset);
        let (s, c) = self.camera.elevation.to_radians().sin_cos();
        let away = V(0., s, c).offset(self.camera.azimuth.to_radians());
        let eye = target + away * self.camera.distance;
        let forward = -away;
        let right = forward.cross(Y).unit();
        let up = right.cross(forward);
        let focal = 1. / (self.camera.vertical_fov.to_radians() * 0.5).tan();
        let near = 0.05;
        let far = 240.;
        let zscale = far / (far - near);
        let aspect = size[0] as f32 / size[1] as f32;
        let row = |v: V, b: f32| [v.0, v.1, v.2, b - v.dot(eye)];
        let clip = [
            row(right * (focal / aspect), 0.),
            row(up * focal, 0.),
            row(forward * zscale, -near * zscale),
            row(forward, 0.),
        ];

        let sun = triple(self.lighting.sun_direction).unit();
        let axis = if sun.1 > 0.985 { crate::vector::Z } else { Y };
        let side = (-sun).cross(axis).unit();
        let vertical = side.cross(-sun);
        let span = (self.camera.distance * 1.85).clamp(12., 125.);
        let step = span / self.shadow_size as f32;
        let basis = |axis: V| {
            let anchor = (axis.dot(target) / step).round() * step;
            let scale = 2. / span;
            [
                axis.0 * scale,
                axis.1 * scale,
                axis.2 * scale,
                -anchor * scale,
            ]
        };
        let depth = -sun * (1. / 256.);
        let shadow = [
            basis(side),
            basis(vertical),
            [depth.0, depth.1, depth.2, 0.5 - depth.dot(target)],
        ];
        Lens {
            eye,
            target,
            clip,
            shadow,
            sun,
            step,
        }
    }
}

pub struct Lens {
    pub eye: V,
    pub target: V,
    pub clip: [[f32; 4]; 4],
    pub shadow: [[f32; 4]; 3],
    pub sun: V,
    pub step: f32,
}

impl Lens {
    pub fn report(&self) -> Value {
        json!({"eye":self.eye.array(),"target":self.target.array(),"sun":self.sun.array(),
            "clip":self.clip,"shadow":self.shadow,"shadow_texel_m":self.step})
    }
    pub fn screen(&self, point: V, size: [u32; 2]) -> Option<[f32; 2]> {
        let [x, y, z, w] = self.clip.map(|[a, b, c, d]| V(a, b, c).dot(point) + d);
        (z >= 0. && z <= w && w > 0.).then(|| {
            [
                (x / w + 1.) * size[0] as f32 * 0.5,
                (1. - y / w) * size[1] as f32 * 0.5,
            ]
        })
    }
}
