//! Presentation-only instructions on the accepted turn timeline.
use crate::{
    performance::Picture,
    scene::{Scene, origin},
    session::{Session, metres},
    vector::{V, Y},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taktvale_action::crossing::{MAX_TICKS, Mission};

#[cfg(test)]
mod tests;

pub const MAX_BYTES: usize = 32 << 10;
const MAX_CUES: usize = 64;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Look {
    Camera,
    Hearth,
    Depot,
    Fox,
    Seat1,
    Seat2,
    Seat3,
    Seat4,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    #[default]
    Neutral,
    Smile,
    Joy,
    Worry,
    Rest,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Gesture {
    #[default]
    None,
    Wave,
    Cheer,
    Warm,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    seat: u8,
    start: u32,
    end: u32,
    fade: Option<u32>,
    look: Option<Look>,
    #[serde(default)]
    face: Face,
    #[serde(default)]
    gesture: Gesture,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acting {
    version: u8,
    cues: Vec<Cue>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Default)]
pub struct Pose {
    pub yaw: f32,
    pub turn: f32,
    pub pitch: f32,
    pub weight: f32,
    pub face: Face,
    pub gesture: Gesture,
    pub reach: f32,
    pub beat: f32,
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub fn schema() -> Value {
    let tick = json!({"type":"integer","minimum":0,"maximum":MAX_TICKS});
    json!({
        "$schema":"https://json-schema.org/draft/2020-12/schema",
        "title":"Timber Crossing acting sheet",
        "description":"Inclusive turn boundaries. Validate cast, targets, fades and conflicts with probe.",
        "type":"object","additionalProperties":false,"required":["version","cues"],
        "properties":{"version":{"const":1},"cues":{"type":"array","maxItems":MAX_CUES,
        "items":{"type":"object","additionalProperties":false,"required":["seat","start","end"],
            "properties":{
                "seat":{"type":"integer","minimum":1,"maximum":4},
                "start":tick,"end":tick,"fade":tick,
                "look":{"enum":["camera","hearth","depot","fox","seat1","seat2","seat3","seat4"]},
                "face":{"enum":["neutral","smile","joy","worry","rest"]},
                "gesture":{"enum":["none","wave","cheer","warm"]}
            },
            "anyOf":[
                {"required":["look"]},
                {"required":["face"],"properties":{"face":{"not":{"const":"neutral"}}}},
                {"required":["gesture"],"properties":{"gesture":{"not":{"const":"none"}}}}
            ]
        }}}
    })
}

impl Look {
    fn seat(self) -> Option<usize> {
        match self {
            Self::Seat1 => Some(0),
            Self::Seat2 => Some(1),
            Self::Seat3 => Some(2),
            Self::Seat4 => Some(3),
            _ => None,
        }
    }

    fn target(self, game: &Session<'_>, scene: &Scene, picture: &Picture) -> V {
        let root = origin(game);
        let w = &game.world;
        match self {
            Self::Camera => scene.lens_at(game, scene.size, picture).eye,
            Self::Hearth => metres(w.survival.expect("hearth validated").hearth, root) + Y * 0.20,
            Self::Depot => metres(w.hauling.expect("depot validated").depot, root) + Y * 0.18,
            Self::Fox => picture.fox + Y * 0.38,
            _ => picture.feet[self.seat().expect("seat target")] + Y * 0.70,
        }
    }
}

impl Acting {
    pub fn read(bytes: &[u8], mission: &Mission) -> Result<Self> {
        ensure!(bytes.len() <= MAX_BYTES, "Acting file exceeds 32 KiB");
        let raw: Value = serde_json::from_slice(bytes)?;
        let mut data: Self = serde_json::from_slice(bytes)?;
        ensure!(
            raw.is_object() && data.version == 1 && data.cues.len() <= MAX_CUES,
            "Expected a version 1 acting sheet with up to 64 cues"
        );
        for (i, cue) in data.cues.iter().enumerate() {
            let obj = raw["cues"][i]
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("Expected a named acting cue"))?;
            ensure!(
                ["look", "gesture", "face"]
                    .iter()
                    .all(|key| obj.get(*key).is_none_or(Value::is_string))
                    && !obj.values().any(Value::is_null),
                "Use names for acting choices and omit unused fields"
            );
            ensure!(
                (1..=4).contains(&cue.seat)
                    && cue.start <= cue.end
                    && cue.end <= mission.ticks()
                    && cue.fade.unwrap_or(0) <= (cue.end - cue.start) / 2,
                "Invalid seat, cue interval or fade at index {i}"
            );
            ensure!(
                cue.look.is_some() || cue.face != Face::Neutral || cue.gesture != Gesture::None,
                "Empty acting cue at index {i}"
            );
            if let Some(look) = cue.look {
                ensure!(
                    look.seat() != Some(usize::from(cue.seat - 1)),
                    "A seat cannot look at itself"
                );
                ensure!(
                    look != Look::Hearth || mission.survival().is_some(),
                    "This plan has no hearth"
                );
                ensure!(
                    look != Look::Depot || mission.hauling().is_some(),
                    "This plan has no depot"
                );
            }
        }
        data.cues.sort_by_key(|c| (c.seat, c.start));
        ensure!(
            !data
                .cues
                .windows(2)
                .any(|p| p[0].seat == p[1].seat && p[0].end >= p[1].start),
            "Cues for one seat cannot share a boundary"
        );
        Ok(data)
    }

    #[cfg(test)]
    pub fn sample(&self, game: &Session<'_>, scene: &Scene) -> [Option<Pose>; 4] {
        self.at(game, scene, &Picture::new(game))
    }

    pub fn at(&self, game: &Session<'_>, scene: &Scene, picture: &Picture) -> [Option<Pose>; 4] {
        let tick = picture.time();
        let mut poses = [None; 4];
        for c in &self.cues {
            if (c.start..=c.end).contains(&picture.tick) {
                let i = usize::from(c.seat - 1);
                let fade = c.fade.unwrap_or(4.min((c.end - c.start) / 2));
                let weight = if fade == 0 {
                    1.
                } else {
                    smooth((tick - c.start as f32).min(c.end as f32 - tick) / fade as f32)
                };
                if weight > 0. {
                    poses[i] = Some(c.pose(game, scene, picture, i, weight));
                }
            }
        }
        poses
    }
}

impl Cue {
    fn pose(
        &self,
        game: &Session<'_>,
        scene: &Scene,
        picture: &Picture,
        i: usize,
        weight: f32,
    ) -> Pose {
        let tick = picture.tick;
        let worker = picture.workers[i];
        let busy = picture.carried[i] != 0 || worker.work(tick).0 > 0.;
        let rest = if busy {
            0.
        } else {
            smooth((worker.idle_turns(tick) as f32 + picture.fraction) / 5.)
        };
        let gesture = if busy { Gesture::None } else { self.gesture };
        let mut pose = Pose {
            yaw: worker.yaw,
            face: self.face,
            gesture,
            weight,
            reach: if gesture == Gesture::None {
                0.
            } else {
                weight * rest
            },
            beat: ((picture.time() - self.start as f32) * std::f32::consts::TAU / 10.).sin(),
            ..Pose::default()
        };
        if let Some(look) = self.look {
            let head = picture.feet[i] + Y * 0.70;
            let d = look.target(game, scene, picture) - head;
            let distance = d.0.hypot(d.2);
            if distance > 0.001 {
                let a = d.0.atan2(d.2) - worker.yaw;
                let delta = a.sin().atan2(a.cos());
                // Keep the feet tracking actual movement. Only idle actors may pivot.
                let turn = delta * weight * rest;
                pose.yaw += turn;
                pose.turn = (delta - turn).clamp(-0.86, 0.86) * weight;
                pose.pitch = (-d.1).atan2(distance).clamp(-0.36, 0.48) * weight;
            }
        }
        pose
    }
}
