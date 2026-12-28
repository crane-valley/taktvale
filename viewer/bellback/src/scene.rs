pub(crate) mod cook;
mod landmark;

use super::take::{Event, Marks};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use taktvale_action::hunt::State;
use taktvale_bellback::{
    landmarks::Landmark,
    math::{Lens, V, Y, metres},
};

pub const DEFAULT: &str = include_str!("../examples/dusk.json");

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Subject {
    pub boundary: u32,
    pub slot: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<usize>,
}

impl Subject {
    fn at(marks: &Marks, event: Event) -> Option<Self> {
        if event.fighter() {
            let slot = if let Event::Guardian { slot, .. } = event {
                marks.guardian.get(usize::from(slot))?.first_target?
            } else {
                marks.subjects.iter().find(|(kind, _)| *kind == event)?.1
            };
            return Some(Self {
                boundary: marks.at(event)?,
                slot,
                site: None,
            });
        }
        let action = marks.route.as_ref()?.subject(event)?;
        Some(Self {
            boundary: action.boundary,
            slot: action.slot,
            site: Some(action.site),
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Focus {
    Court,
    Guardian,
    Event,
    Player,
    Pair,
    Landmark(landmark::Target),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub focus: Focus,
    #[serde(skip)]
    pub subject: Option<Subject>,
    pub azimuth: f32,
    pub elevation: f32,
    pub distance: f32,
    pub height: f32,
    pub fov: f32,
}

impl Camera {
    pub fn controlled(mut self) -> Self {
        if self.subject.take().is_some() || matches!(self.focus, Focus::Landmark(_)) {
            self.focus = Focus::Player;
        }
        self
    }

    pub(crate) fn check(self) -> Result<()> {
        ensure!(
            (-360.0..=360.).contains(&self.azimuth)
                && (0.0..=85.).contains(&self.elevation)
                && (1.0..=40.).contains(&self.distance)
                && (0.25..=7.).contains(&self.height)
                && (20.0..=86.).contains(&self.fov),
            "Invalid orbit"
        );
        if matches!(self.focus, Focus::Landmark(_)) {
            let (up, horizontal) = self.elevation.to_radians().sin_cos();
            // Cover the swept sail tips, the mast and the pennant throughout an orbit.
            ensure!(
                self.distance * horizontal >= 4.5 || self.height + self.distance * up >= 13.5,
                "Landmark camera must clear the tower and sails"
            );
        }
        Ok(())
    }

    pub fn lens(
        self,
        fight: &State,
        seat: usize,
        size: [u32; 2],
        sim: Option<&taktvale_bellback::battle::physics::Ensemble>,
    ) -> Lens {
        let boss = metres(fight.boss.at, [0; 3]);
        let hero = metres(fight.members[seat].body.feet().world(), [0; 3]);
        let hero = sim.map_or(hero, |s| s.tracking(seat, hero));
        let (pivot, distance) = match self.focus {
            Focus::Court => (V::default(), self.distance),
            Focus::Guardian => (boss, self.distance),
            Focus::Player | Focus::Event | Focus::Landmark(_) => (hero, self.distance),
            Focus::Pair => (
                boss.blend(hero, 0.36),
                self.distance.max(4.5 + (hero - boss).length() * 0.75),
            ),
        };
        self.orbit(pivot, distance, size)
    }

    pub fn road(
        self,
        trip: &taktvale_bellback::journey::Trip<'_>,
        size: [u32; 2],
        landmarks: &[Landmark],
    ) -> Lens {
        let center = trip.feet();
        let next = trip.destination().unwrap_or(center);
        let v = next - center;
        let pivot = match self.focus {
            Focus::Player | Focus::Landmark(_) => center,
            Focus::Event => self
                .subject
                .and_then(|a| a.site)
                .map_or(center, |site| trip.subject(site)),
            Focus::Pair => center + v * (1.6 / v.length().max(4.)),
            Focus::Court => V::default(),
            Focus::Guardian => next,
        };
        let mut lens = self.orbit(pivot, self.distance, size);
        let from = pivot + Y * self.height;
        let reach = trip.clearance_with(from, lens.eye - from, landmarks);
        lens.eye = from - lens.forward * reach;
        lens
    }

    fn orbit(self, pivot: V, distance: f32, size: [u32; 2]) -> Lens {
        let (s, c) = self.elevation.to_radians().sin_cos();
        let forward = -V(0., s, c).offset(self.azimuth.to_radians());
        let eye = pivot + Y * self.height - forward * distance;
        let right = forward.cross(Y).unit();
        let up = right.cross(forward);
        Lens {
            eye,
            right,
            up,
            forward,
            aspect: size[0] as f32 / size[1] as f32,
            focal: 1. / (self.fov.to_radians() * 0.5).tan(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub toward_sun: [f32; 3],
    pub sunlight: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub mist: [f32; 3],
    pub density: f32,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub id: String,
    pub event: Event,
    pub shift: i32,
    pub camera: Camera,
}

impl Shot {
    pub fn view(&self, marks: &Marks) -> Camera {
        let mut camera = self.camera;
        if matches!(camera.focus, Focus::Event) {
            camera.subject = Subject::at(marks, self.event);
        }
        camera
    }

    pub fn resolve(&self, marks: &Marks) -> Option<u32> {
        if !self.on_map(marks) {
            return None;
        }
        marks
            .at(self.event)?
            .checked_add_signed(self.shift)
            .filter(|&t| marks.visible(t))
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub format: u8,
    #[serde(default, skip_serializing_if = "is_false")]
    pub expedition: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub landmarks: Vec<Landmark>,
    pub size: [u32; 2],
    pub fps: u16,
    pub samples: u32,
    pub shadow_size: u32,
    pub seat: usize,
    pub indicators: bool,
    pub leaves: u16,
    pub sparks: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pickup: Option<taktvale_bellback::journey::pickup::Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guardian_motion: Option<crate::motion::Score>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fighter_motion: Option<taktvale_bellback::battle::kinetics::Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<crate::impact::Style>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamics: Option<taktvale_bellback::battle::physics::Settings>,
    pub camera: Camera,
    pub lighting: Light,
    pub shots: Vec<Shot>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Scene {
    pub fn impact_style(&self) -> Option<crate::impact::Style> {
        self.impact.map(|mut style| {
            if self.dynamics.is_some() {
                style.mantle_percent = 0;
            }
            style
        })
    }

    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() <= 16384, "Scene exceeds 16 KiB");
        let scene = Self::checked(serde_json::from_slice(data)?)?;
        if scene.guardian_motion.is_some()
            || scene.fighter_motion.is_some()
            || scene.impact.is_some()
            || scene.dynamics.is_some()
        {
            ensure!(
                serde_json::to_vec_pretty(&scene)?.len() <= 16384,
                "Expanded motion scene exceeds the exported 16 KiB scene budget"
            );
        }
        Ok(scene)
    }

    pub(crate) fn export(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() <= 16384, "Expanded scene exceeds 16 KiB");
        Ok(bytes)
    }

    fn checked(mut scene: Self) -> Result<Self> {
        Landmark::check_all(&scene.landmarks, scene.expedition)?;
        ensure!(
            scene.format == 1 && scene.seat < 4,
            "Expected scene format 1 and seat 0 to 3"
        );
        let [w, h] = scene.size;
        ensure!(
            (320..=3840).contains(&w)
                && (180..=2160).contains(&h)
                && matches!(scene.samples, 1 | 4)
                && (1..=240).contains(&scene.fps)
                && matches!(scene.shadow_size, 512 | 1024 | 2048),
            "Invalid frame or shadow size"
        );
        ensure!(
            scene.leaves <= 512 && scene.sparks <= 128,
            "Use at most 512 leaves and 128 sparks"
        );
        if let Some(style) = scene.pickup {
            ensure!(scene.expedition, "Pickup motion requires an expedition");
            style.check()?;
        }
        if let Some(score) = &scene.guardian_motion {
            score.check()?;
        }
        if let Some(style) = scene.fighter_motion {
            ensure!(
                style.attack_percent <= 100 && style.reaction_percent <= 100,
                "Fighter motion percentages must be in 0..=100"
            );
        }
        if let Some(physics) = scene.dynamics {
            physics.check()?;
        }
        if let Some(style) = scene.impact {
            style.check()?;
        }
        let light = scene.lighting;
        let [x, y, z] = light.toward_sun;
        ensure!(
            y > 0.
                && (0.5..=2.).contains(&V(x, y, z).length())
                && [light.sunlight, light.ground, light.sky]
                    .into_iter()
                    .flatten()
                    .all(|v| (0.0..=5.).contains(&v))
                && light.mist.into_iter().all(|v| (0.0..=1.).contains(&v))
                && (0.0..=0.01).contains(&light.density),
            "Invalid lighting"
        );
        scene.camera.check()?;
        ensure!(
            !matches!(scene.camera.focus, Focus::Event | Focus::Landmark(_)),
            "Event or landmark focus needs a named shot"
        );
        ensure!(
            (1..=16).contains(&scene.shots.len()),
            "Use one to sixteen shots"
        );
        let mut names = BTreeSet::new();
        for shot in &mut scene.shots {
            shot.bind(&scene.landmarks)?;
            if let Event::Guardian { slot, .. } = shot.event {
                ensure!(
                    usize::from(slot) < taktvale_action::hunt::MAX_MOVES,
                    "Guardian shot slot is out of range"
                );
            }
            ensure!(
                (1..=28).contains(&shot.id.len())
                    && shot.id.as_bytes()[0].is_ascii_lowercase()
                    && shot
                        .id
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                    && names.insert(&shot.id),
                "Invalid or repeated shot name"
            );
            ensure!(
                shot.shift.unsigned_abs() <= 3600,
                "Shot offset exceeds a minute"
            );
            shot.camera.check()?;
            ensure!(
                scene.expedition || !shot.event.trail(),
                "Travel shots require an expedition scene"
            );
            ensure!(
                !matches!(shot.camera.focus, Focus::Event)
                    || shot.event.action()
                    || shot.event.fighter(),
                "Event focus requires a recorded traveler action, strike or injury"
            );
        }
        Ok(scene)
    }
}
