use crate::{
    gpu::{H, W},
    math::{Lens, V, View, Y},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
};

pub type Anchors = BTreeMap<String, V>;
const MAX_PLAN: u64 = 16_384;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub(crate) version: u8,
    pub(crate) height: u32,
    pub markers: bool,
    pub diagnostics: bool,
    pub(crate) shots: Vec<Shot>,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shot {
    pub(crate) name: String,
    pub(crate) eye: Point,
    pub(crate) target: Point,
    pub(crate) fov_y: f32,
    #[serde(default)]
    pub(crate) roll: f32,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Point {
    pub(crate) anchor: String,
    pub(crate) offset: [f32; 3],
}

impl Point {
    pub(crate) fn resolve(&self, anchors: &Anchors) -> Result<V> {
        let [x, y, z] = self.offset;
        ensure!(
            self.offset.iter().all(|v| v.abs() <= 256.),
            "Camera offsets must stay within 256 metres"
        );
        let origin = anchors.get(&self.anchor).with_context(|| {
            format!(
                "Unknown camera anchor {:?}. Choose from {:?}",
                self.anchor,
                anchors.keys()
            )
        })?;
        Ok(*origin + V(x, y, z))
    }
}

impl Shot {
    fn label(&self) -> String {
        format!("shot-{}", self.name)
    }
    pub(crate) fn lens(&self, anchors: &Anchors) -> Result<Lens> {
        let eye = self.eye.resolve(anchors)?;
        let dir = self.target.resolve(anchors)? - eye;
        ensure!(
            (0.1..=300.).contains(&dir.length()),
            "Choose a target between 0.1 and 300 metres from the eye"
        );
        ensure!(
            (12.0..=110.0).contains(&self.fov_y) && self.roll.abs() <= 180.,
            "Invalid vertical field of view or roll"
        );
        let forward = dir.unit();
        let axis = forward.cross(Y);
        ensure!(axis.length() > 0.001, "Avoid a vertical camera axis");
        let side = axis.unit();
        let up = side.cross(forward);
        let (s, c) = self.roll.to_radians().sin_cos();
        Ok(Lens {
            eye,
            forward,
            right: side * c + up * s,
            up: up * c - side * s,
            aspect: W as f32 / H as f32,
            focal: 1. / (self.fov_y.to_radians() * 0.5).tan(),
        })
    }
}
pub struct Take {
    pub label: String,
    pub view: Option<View>,
    pub lens: Lens,
}
impl Plan {
    pub fn uses(&self, name: &str) -> bool {
        self.shots
            .iter()
            .any(|s| s.eye.anchor == name || s.target.anchor == name)
    }
    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_PLAN + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_PLAN, "Camera plan exceeds 16 KiB");
        serde_json::from_slice::<Self>(&bytes)?.checked()
    }
    pub(crate) fn checked(self) -> Result<Self> {
        ensure!(
            self.version == 1 && matches!(self.height, 720 | 1080 | 1440),
            "Expected camera plan 1 at 720, 1080 or 1440"
        );
        ensure!(
            (1..=8).contains(&self.shots.len()),
            "Choose one through eight shots"
        );
        let mut names = BTreeSet::new();
        for shot in &self.shots {
            ensure!(
                (1..=32).contains(&shot.name.len())
                    && shot
                        .name
                        .bytes()
                        .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || v == b'-')
                    && names.insert(&shot.name),
                "Use distinct shot names of 1 to 32 lowercase ASCII letters, digits or hyphens"
            );
        }
        Ok(self)
    }
    pub fn size(&self) -> [u32; 2] {
        [self.height / 9 * 16, self.height]
    }
    pub fn attach(&self, manifest: &mut Value, anchors: &Anchors) {
        manifest["version"] = json!(2);
        manifest["size"] = json!(self.size());
        manifest["director"] = json!(self);
        manifest["anchors"] = bindings(anchors);
        manifest["presentation"]["hud"] = json!(false);
    }
    pub fn labels(&self) -> Vec<String> {
        self.shots.iter().map(Shot::label).collect()
    }
    pub fn load(v: &Value) -> Result<Option<Self>> {
        if v["version"] == 1 {
            ensure!(
                v.get("director").is_none() && v["size"] == json!([W, H]),
                "Invalid standard capture"
            );
            return Ok(None);
        }
        ensure!(v["version"] == 2, "Unknown capture version");
        let plan = serde_json::from_value::<Self>(v["director"].clone())?.checked()?;
        ensure!(
            v["size"] == json!(plan.size()) && v["presentation"]["hud"] == false,
            "Inconsistent camera plan"
        );
        Ok(Some(plan))
    }
}
pub fn bindings(anchors: &Anchors) -> Value {
    json!(
        anchors
            .iter()
            .map(|(k, v)| (k, v.array()))
            .collect::<BTreeMap<_, _>>()
    )
}
pub fn takes(
    plan: Option<&Plan>,
    anchors: &Anchors,
    defaults: &[(&str, View)],
    mut camera: impl FnMut(View) -> Lens,
) -> Result<Vec<Take>> {
    if let Some(plan) = plan {
        return plan
            .shots
            .iter()
            .map(|shot| {
                let lens = shot
                    .lens(anchors)
                    .with_context(|| format!("Shot {}", shot.name))?;
                Ok(Take {
                    label: shot.label(),
                    view: None,
                    lens,
                })
            })
            .collect();
    }
    Ok(defaults
        .iter()
        .map(|&(name, view)| Take {
            label: name.to_owned(),
            view: Some(view),
            lens: camera(view),
        })
        .collect())
}
pub fn verify(v: &Value, anchors: &Anchors, takes: &[Take]) -> Result<()> {
    if v["version"] == 2 {
        ensure!(
            crate::capture::close(&bindings(anchors), &v["anchors"]),
            "Camera anchors disagree with replay"
        );
    }
    ensure!(
        v["cameras"]
            .as_object()
            .is_some_and(|c| c.len() == takes.len()),
        "Unexpected camera count"
    );
    for t in takes {
        ensure!(
            crate::capture::close(&t.lens.record(), &v["cameras"][&t.label]),
            "Inconsistent camera {}",
            t.label
        );
    }
    Ok(())
}

pub fn example(scene: &str) -> Result<()> {
    let data = match scene {
        "hunt" => include_str!("../../cameras/hunt.json"),
        "tor" => include_str!("../../cameras/tor.json"),
        "lotus" => include_str!("../../cameras/lotus.json"),
        "impact" => include_str!("../../cameras/impact.json"),
        "camp" => include_str!("../../cameras/camp.json"),
        _ => bail!("Choose hunt, impact, camp, lotus or tor"),
    };
    println!("{}", data.trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan() -> Plan {
        serde_json::from_str(include_str!("../../cameras/hunt.json")).unwrap()
    }
    #[test]
    fn bounded_paths_sizes_and_unique_labels() {
        for config in [
            include_str!("../../cameras/hunt.json"),
            include_str!("../../cameras/tor.json"),
            include_str!("../../cameras/lotus.json"),
            include_str!("../../cameras/impact.json"),
            include_str!("../../cameras/camp.json"),
        ] {
            let p = serde_json::from_str::<Plan>(config)
                .unwrap()
                .checked()
                .unwrap();
            assert_eq!(p.size()[0] * 4 % 256, 0);
        }
        for name in ["", "../control", "A", "nul.txt", "a/b", "\\", "a:b"] {
            let mut p = plan();
            p.shots[0].name = name.to_owned();
            assert!(p.checked().is_err());
        }
        let mut p = plan();
        p.shots[0].name = p.shots[1].name.clone();
        assert!(p.checked().is_err());
        let mut p = plan();
        p.height = 10_000;
        assert!(p.checked().is_err());
        let mut p = plan();
        p.shots.clear();
        assert!(p.checked().is_err());
        let mut v = json!(plan());
        v["shots"][0]["file"] = json!("bad");
        assert!(serde_json::from_value::<Plan>(v).is_err());
    }
    #[test]
    fn transformed_camera_is_orthonormal_and_resolves_both_anchors() {
        let mut shot = Shot {
            name: "test".into(),
            eye: Point {
                anchor: "one".into(),
                offset: [0., 1., 4.],
            },
            target: Point {
                anchor: "two".into(),
                offset: [0., 1., 0.],
            },
            fov_y: 60.,
            roll: 29.,
        };
        let anchors = Anchors::from([("one".into(), V(0., 0., 1.)), ("two".into(), V(2., 0., 0.))]);
        assert!(shot.lens(&Anchors::new()).is_err());
        let lens = shot.lens(&anchors).unwrap();
        assert!((lens.up.dot(lens.right)).abs() < 1e-6);
        assert!((lens.right.cross(lens.forward) - lens.up).length() < 1e-6);
        let (x, y) = lens.project(V(2., 1., 0.)).unwrap();
        assert!((x - 0.5).abs() < 1e-6 && (y - 0.5).abs() < 1e-6);
        shot.fov_y = 0.;
        assert!(shot.lens(&anchors).is_err());
        shot.fov_y = 30.;
        for point in [
            [0., 1., 4.],
            [0., -1., 4.],
            [300., 1., 4.],
            [f32::NAN, 2., 1.],
        ] {
            shot.target = Point {
                anchor: "one".into(),
                offset: point,
            };
            assert!(shot.lens(&anchors).is_err());
        }
    }
    #[test]
    fn replay_checks_anchors_transform_and_output_size() -> Result<()> {
        let mut p = plan();
        p.shots.truncate(1);
        let anchors = Anchors::from([("p1".into(), V(0., 0., 5.)), ("boss".into(), V::default())]);
        let mut v = json!({"presentation":{}});
        p.attach(&mut v, &anchors);
        let list = takes(Some(&p), &anchors, &[], |_| unreachable!())?;
        v["cameras"][&list[0].label] = list[0].lens.record();
        let decoded = Plan::load(&v)?.unwrap();
        let shots = takes(Some(&decoded), &anchors, &[], |_| unreachable!())?;
        verify(&v, &anchors, &shots)?;
        let mut moved = v.clone();
        moved["anchors"]["p1"][0] = json!(0.1);
        assert!(verify(&moved, &anchors, &shots).is_err());
        moved = v.clone();
        moved["cameras"][&list[0].label]["focal"] = json!(1.);
        assert!(verify(&moved, &anchors, &shots).is_err());
        v["size"] = json!([W, H]);
        assert!(Plan::load(&v).is_err());
        v["version"] = json!(1);
        assert!(Plan::load(&v).is_err());
        Ok(())
    }
}
