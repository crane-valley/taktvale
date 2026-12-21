//! A cheap camera check against the room's collision boxes, independent of GPU state.
use super::project::{Edit, Patch, Session, put};
use crate::{director::Shot, math::*};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};
use taktvale_action::space3::{Point, Solid};

#[derive(Debug, Serialize)]
pub struct Sight {
    pub clear: usize,
    pub outside: usize,
    pub blocked: usize,
    pub occluders: BTreeSet<u32>,
}
impl Sight {
    pub fn open(&self) -> bool {
        self.blocked == 0 && self.outside == 0
    }
}
fn target(lens: Lens, feet: V, solids: &[Solid], width: f32) -> Sight {
    let mut result = Sight {
        clear: 0,
        outside: 0,
        blocked: 0,
        occluders: BTreeSet::new(),
    };
    let across = V(lens.right.0, 0., lens.right.2).unit() * width;
    for point in [
        feet + Y * 0.29,
        feet + Y,
        feet + Y * 1.63,
        feet + Y * 1.11 - across,
        feet + Y * 1.11 + across,
    ] {
        if !lens
            .project(point)
            .is_some_and(|(u, v)| (0.045..=0.955).contains(&u) && (0.045..=0.955).contains(&v))
        {
            result.outside += 1;
            continue;
        }
        let ray = lens.eye - point;
        let hit = solids
            .iter()
            .filter_map(|s| {
                let entry = intercept(point, ray, metres(s.min, [0; 3]), metres(s.max, [0; 3]))?;
                (entry <= 1.).then_some((entry, s.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = hit {
            result.blocked += 1;
            result.occluders.insert(id);
        } else {
            result.clear += 1;
        }
    }
    result
}
fn samples(s: &Session, shot: &Shot, at: Point) -> Result<Sight> {
    Ok(target(
        shot.lens(&s.project.anchors(at))?,
        metres(at, [0; 3]),
        s.track.room.space().solids(),
        0.21,
    ))
}
pub fn current(s: &Session) -> Result<Sight> {
    samples(s, s.project.shot()?, s.play.state().body.feet().world())
}
pub fn inspect(s: &Session) -> Result<Value> {
    let shot = s.project.shot()?;
    let mut bad = 0;
    let mut first = None;
    let mut blocked = 0;
    let mut outside = 0;
    let mut worst = 5;
    for (i, &at) in s.track.positions.iter().enumerate() {
        let v = samples(s, shot, at)?;
        if !v.open() {
            bad += 1;
            blocked += usize::from(v.blocked > 0);
            outside += usize::from(v.outside > 0);
            worst = worst.min(v.clear);
            if first.is_none() {
                first = Some(json!({"tick":i,"samples":v}));
            }
        }
    }
    Ok(
        json!({"version":1,"revision":s.project.id(),"camera":shot.name,
        "tick":s.project.tick,"current":current(s)?,"samples_per_input":5,
        "count":s.track.positions.len(),"flagged":bad,"blocked":blocked,"outside":outside,
        "fewest_clear":worst,"first":first}),
    )
}
pub fn proposal(s: &Session) -> Result<Shot> {
    let at = s.play.state().body.feet().world();
    let feet = metres(at, [0; 3]);
    let original = s.project.shot()?;
    if current(s)?.open() {
        return Ok(original.clone());
    }
    let eye = s.view()?.eye - feet;
    let yaw = eye.0.atan2(eye.2);
    let mut best = None;
    let mut cost = f32::INFINITY;
    for delta in [
        0.,
        -0.25,
        0.25,
        -0.5,
        0.5,
        -0.83,
        0.83,
        -1.25,
        1.25,
        -1.8,
        1.8,
        -2.42,
        2.42,
        std::f32::consts::PI,
    ] {
        for (radius, y) in [
            (4.4, 1.75),
            (4.9, 2.76),
            (3.38, 1.88),
            (4.5, 4.24),
            (2.6, 4.69),
            (1.8, 7.27),
        ] {
            let p = Z.offset(yaw + delta) * radius + Y * y;
            let score = (p - eye).length() + 0.55 * delta.abs();
            if score >= cost {
                continue;
            }
            let mut shot = original.clone();
            shot.eye.anchor = "traveller".into();
            shot.target.anchor = "traveller".into();
            shot.eye.offset = p.array().map(|v| (v * 4096.).round() / 4096.);
            shot.target.offset = [0., 1., 0.];
            shot.roll = 0.;
            shot.fov_y = shot.fov_y.clamp(42., 66.);
            if samples(s, &shot, at)?.open() {
                let margin = target(
                    shot.lens(&s.project.anchors(at))?,
                    feet,
                    s.track.room.space().solids(),
                    1.,
                );
                let adjusted = score + 2. * (5 - margin.clear) as f32;
                if adjusted < cost {
                    cost = adjusted;
                    best = Some(shot);
                }
            }
        }
    }
    best.context("No clear camera among the bounded candidates")
}
pub fn suggest(s: &Session, path: &Path) -> Result<Value> {
    let shot = proposal(s)?;
    let after = samples(s, &shot, s.play.state().body.feet().world())?;
    ensure!(after.open(), "No clear proposal");
    let changed = *s.project.shot()? != shot;
    let patch = Patch {
        version: 1,
        base: s.project.id(),
        edits: vec![Edit::Camera { shot }],
    };
    put(path, &patch)?;
    Ok(json!({"version":1,"base":patch.base,"changed":changed,"before":current(s)?,"after":after}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detect_the_gate_and_propose_a_clear_shot_without_changing_the_route() {
        let mut s = super::super::example("lotus").unwrap();
        let digest = s.track.digest.clone();
        assert!(current(&s).unwrap().open());
        assert_eq!(proposal(&s).unwrap(), *s.project.shot().unwrap());
        s.seek(250).unwrap();
        let before = current(&s).unwrap();
        assert!(before.blocked > 0, "{before:?}");
        let shot = proposal(&s).unwrap();
        s.apply([Edit::Camera { shot }]).unwrap();
        assert!(current(&s).unwrap().open());
        assert_eq!(s.track.digest, digest);
    }
    #[test]
    fn count_offscreen_samples_separately() {
        let mut s = super::super::example("lotus").unwrap();
        let mut shot = s.project.shot().unwrap().clone();
        shot.target.offset = [8., 1., 9.];
        s.apply([Edit::Camera { shot }]).unwrap();
        let v = current(&s).unwrap();
        assert_eq!((v.outside, v.blocked, v.clear), (5, 0, 0));
    }
}
