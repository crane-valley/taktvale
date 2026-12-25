//! Camera data uses metre offsets from the actor's feet. Every cue
//! addresses one exact view from one confirmed sequence.
use crate::{math::*, mesh::Mesh, terrain::Chart};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_observer::wilds::{
    Kind,
    feed::{Actor, View},
    network::record::Recording,
};
use taktvale_view::{
    meadow::Terrain,
    rig::{Batch, Book},
    wind::{Volume, Weather, WorldFocus},
};
pub mod brief;
mod choose;
pub use choose::track;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub toward_sun: [f32; 3],
    pub sunlight: [f32; 3],
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    pub mist: [f32; 3],
    pub density: f32,
}

impl Light {
    fn validate(&self) -> Result<()> {
        let valid = |v: [f32; 3], max: f32| v.iter().all(|x| (0.0..=max).contains(x));
        ensure!(
            self.toward_sun.iter().all(|v| (-1.0..=1.).contains(v)) && self.toward_sun[1] >= 0.08,
            "Choose a sun direction above the horizon"
        );
        ensure!(
            valid(self.sunlight, 8.)
                && valid(self.sky, 2.)
                && valid(self.ground, 2.)
                && valid(self.mist, 1.)
                && (0.00009..=0.0015).contains(&self.density),
            "Invalid lighting or fog"
        );
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    pub tick: u32,
    pub subject: u64,
    pub eye_m: [f32; 3],
    pub aim_m: [f32; 3],
    pub fov_y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    version: u8,
    history_sha256: String,
    pub size: [u32; 2],
    pub samples: u8,
    pub shadow_size: u32,
    pub lighting: Light,
    pub wind: Weather,
    pub cues: Vec<Cue>,
}

fn view_at(film: &Recording, tick: u32) -> Result<&View> {
    film.at(tick)
        .with_context(|| format!("Boundary {tick} is absent. Read inspect for available ticks"))
}
pub(crate) fn actor(view: &View, id: u64) -> Result<Actor> {
    view.actors()
        .iter()
        .find(|a| a.body.id == id)
        .copied()
        .with_context(|| format!("Actor {id} absent at tick {}", view.tick()))
}
pub(crate) fn distance(a: Actor, b: Actor) -> i64 {
    a.at.into_iter()
        .zip(b.at)
        .map(|(x, z)| (i64::from(x) - i64::from(z)).pow(2))
        .sum()
}
pub(crate) fn position(a: Actor) -> Value {
    json!({"id":a.body.id,"at":a.at,"heading":a.body.heading,"motion":a.body.motion,"kind":a.body.kind})
}
pub(crate) fn observer_id(film: &Recording) -> u64 {
    u64::from(film.slot()) + 1
}
pub(crate) const NEAR: i64 = (37 * 4096i64).pow(2);

pub fn scout(film: &Recording, tick: u32) -> Result<Value> {
    let v = view_at(film, tick)?;
    let me = actor(v, observer_id(film))?;
    let mut nearby = v
        .actors()
        .iter()
        .copied()
        .filter(|&a| distance(me, a) <= NEAR)
        .collect::<Vec<_>>();
    nearby.sort_unstable_by_key(|&a| (distance(me, a), a.body.id));
    let list: Vec<_> = nearby
        .into_iter()
        .map(|a| {
            let mut row = position(a);
            row["distance_squared"] = distance(a, me).into();
            row
        })
        .collect();
    Ok(
        json!({"ok":true,"record":film.summary(),"tick":tick,"observer":me.body.id,
        "delivered":v.actors().len(),"nearby":list}),
    )
}

pub fn vector([x, y, z]: [f32; 3]) -> V {
    V(x, y, z)
}

pub struct Frame {
    pub chart: Chart,
    pub lens: Lens,
    pub focus: V,
    pub models: Mesh,
    pub batch: Batch,
    pub report: Value,
}

fn visible(lens: &Lens, body: V) -> bool {
    lens.project(body)
        .is_some_and(|(x, y)| (0.0..=1.).contains(&x) && (0.0..=1.).contains(&y))
}
impl Cue {
    pub(crate) fn centered(&self, film: &Recording) -> Result<bool> {
        let (_, lens, subject, feet) = self.camera(film)?;
        Ok(visible(
            &lens,
            feet + Y * choose::dimensions(subject.body.kind).1,
        ))
    }
    pub(crate) fn camera(&self, film: &Recording) -> Result<(Chart, Lens, Actor, V)> {
        let view = view_at(film, self.tick)?;
        let subject = actor(view, self.subject)?;
        let at = actor(view, observer_id(film))?;
        ensure!(
            distance(subject, at) <= NEAR,
            "Choose an actor within 37 metres"
        );
        let chart = Chart::around(subject.at, film.plan().seed);
        let feet = chart.feet(subject.at);
        let eye = feet + vector(self.eye_m);
        let aim = feet + vector(self.aim_m);
        ensure!(
            (0.5..=18.).contains(&vector(self.eye_m).length()) && vector(self.aim_m).length() <= 4.,
            "Use bounded offsets in metres"
        );
        ensure!(
            (12.0..=100.).contains(&self.fov_y) && (aim - eye).length() > 0.4,
            "Invalid field of view or camera arm"
        );
        ensure!(
            eye.1 > chart.height(eye.0, eye.2).max(0.) + 0.09,
            "The camera is below the terrain or water"
        );
        let forward = (aim - eye).unit();
        ensure!(forward.1.abs() < 0.995, "Choose a nonvertical camera");
        let right = forward.cross(Y).unit();
        let lens = Lens {
            eye,
            right,
            forward,
            up: right.cross(forward).unit(),
            aspect: 16. / 9.,
            focal: 1. / (self.fov_y.to_radians() * 0.5).tan(),
        };
        Ok((chart, lens, subject, feet))
    }
}

impl Script {
    pub fn read(film: &Recording, data: &[u8]) -> Result<Self> {
        let v: Value = serde_json::from_slice(data)?;
        ensure!(
            v.is_object()
                && v["wind"].is_object()
                && v["lighting"].is_object()
                && v["cues"]
                    .as_array()
                    .is_some_and(|c| c.iter().all(Value::is_object)),
            "Expected a camera script with named fields"
        );
        let script: Self = serde_json::from_slice(data)?;
        script.validate(film)?;
        Ok(script)
    }
    fn validate(&self, film: &Recording) -> Result<()> {
        ensure!(
            self.version == 1 && film.summary()["history_sha256"] == self.history_sha256,
            "Wrong camera version or view history"
        );
        ensure!(
            matches!(
                self.size,
                [1280, 720] | [1920, 1080] | [2560, 1440] | [3840, 2160]
            ) && matches!(self.samples, 1 | 4)
                && matches!(self.shadow_size, 1024 | 2048),
            "Choose a supported capture size, sample count and shadow size"
        );
        ensure!(
            (1..=8).contains(&self.cues.len())
                && self.cues.windows(2).all(|p| p[0].tick <= p[1].tick),
            "Use one to eight ordered shots"
        );
        self.lighting.validate()?;
        self.wind.validate()?;
        for (i, c) in self.cues.iter().enumerate() {
            c.camera(film)
                .with_context(|| format!("Invalid /cues/{i}"))?;
        }
        Ok(())
    }
    pub fn frame(&self, film: &Recording, cue: &Cue, art: &Book) -> Result<Frame> {
        let (chart, lens, subject, feet) = cue.camera(film)?;
        let view = view_at(film, cue.tick)?;
        let mut models = Mesh::default();
        crate::fauna::populate(
            &mut models,
            chart,
            view.actors(),
            lens.eye,
            view.tick() as f32 / 60.,
            observer_id(film),
        );
        let [x, z] = chart.origin.map(|v| i64::from(v) * 4096);
        let mut wind = Volume::default();
        let focus = WorldFocus::new([x, 0, z])?;
        wind.refresh_world(self.wind, u64::from(cue.tick), focus, &[]);
        let batch = art.batch(&models, &wind)?;
        ensure!(batch.vertices > 0, "Missing traveler rig");
        let body = feet + Y * choose::dimensions(subject.body.kind).1;
        let in_frame = visible(&lens, body);
        let report = json!({"tick":cue.tick,"subject":position(subject),"observer":observer_id(film),
            "origin_m":chart.origin,"feet_m":feet.array(),
            "framing":{"feet":lens.project(feet),"body":lens.project(body),"inside":in_frame},"delivered":view.actors().len(),
            "actor_vertices":models.count(),"rig_vertices":batch.vertices,"wind":wind.record(),"lens":lens.record()});
        Ok(Frame {
            chart,
            lens,
            models,
            focus: feet,
            batch,
            report,
        })
    }
    pub fn inspect(&self, film: &Recording) -> Result<Value> {
        let art = Book::travellers()?;
        let mut districts = std::collections::BTreeMap::new();
        let mut rows = Vec::new();
        for cue in &self.cues {
            let frame = self.frame(film, cue, &art)?;
            if let std::collections::btree_map::Entry::Vacant(e) =
                districts.entry(frame.chart.origin)
            {
                let ground = frame.chart.district()?;
                e.insert(ground.count());
            }
            let mut row = frame.report;
            row["world_vertices"] = districts[&frame.chart.origin].into();
            row["target_screen"] = json!(frame.lens.project(frame.focus + vector(cue.aim_m)));
            ensure!(
                frame.models.count().is_multiple_of(3) && frame.batch.vertices.is_multiple_of(3),
                "Partial triangle"
            );
            rows.push(row);
        }
        Ok(json!({"ok":true,"record":film.summary(),"districts":districts.len(),"frames":rows}))
    }
}
