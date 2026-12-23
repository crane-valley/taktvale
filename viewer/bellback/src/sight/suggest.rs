//! Search a fixed orbit neighborhood, then rebuild the strongest alternatives.
use super::{Camera, Coverage, Framing, Image, Lens, Study, Trip, count};
use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};

use std::{cmp::Reverse, collections::BinaryHeap};

const REBUILDS: usize = 6;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Score {
    clear: u32,
    whole: u32,
}

fn selected(id: &str, target: &str) -> bool {
    match target {
        "all" => true,
        "party" => matches!(id, "p1" | "p2" | "p3" | "p4"),
        other => other == id,
    }
}

fn score(points: impl Iterator<Item = u8>) -> Score {
    let mut result = Score { clear: 0, whole: 0 };
    for n in points {
        result.clear += u32::from(n);
        result.whole += u32::from(usize::from(n) == super::POINTS);
    }
    result
}

fn complete(frame: &[Framing<'_>], target: &str) -> Score {
    score(
        frame
            .iter()
            .filter(|s| selected(s.id, target))
            .map(|s| s.clear),
    )
}

fn alternatives(camera: Camera) -> impl Iterator<Item = Camera> {
    [
        0., -9., 9., -21., 21., -42., 42., -62., 62., -82., 82., -132., 132., 180.,
    ]
    .into_iter()
    .flat_map(move |yaw| {
        let azimuth = (camera.azimuth + yaw + 180.).rem_euclid(360.) - 180.;
        [
            (0., 1., 0., 0.),
            (8., 1., 0., 0.),
            (-6., 1.22, 4., 0.),
            (0., 1.55, 8., 0.),
            (15., 1.32, 4., 0.),
            (26., 1.65, 9., 0.),
            (-30., 2., 14., 2.4),
            (-10., 2.5, 15., 3.5),
        ]
        .into_iter()
        .map(move |(pitch, distance, angle, lift)| Camera {
            height: (camera.height + lift).min(7.),
            azimuth,
            elevation: (camera.elevation + pitch).clamp(0., 85.),
            distance: (camera.distance * distance).min(40.),
            fov: (camera.fov + angle).min(86.),
            ..camera
        })
        .chain([
            Camera {
                azimuth,
                height: 1.4,
                distance: 6.8,
                elevation: 12.,
                fov: 48.,
                ..camera
            },
            Camera {
                azimuth,
                height: 4.9,
                distance: 30.,
                elevation: 0.,
                fov: 63.,
                ..camera
            },
        ])
    })
}

fn rank(study: &Study<'_>, lens: Lens, coverage: Coverage, target: &str) -> (Score, (usize, u32)) {
    let mut inner = 0;
    let mut height = 0;
    let safe = 0.14..=0.86;
    let upper = score(
        study
            .actors
            .iter()
            .filter(|s| selected(&s.id, target))
            .map(|s| {
                let samples = study.measure(lens, coverage, s);
                inner += samples
                    .iter()
                    .filter(|p| {
                        p.status == super::Status::Clear
                            && p.uv
                                .is_some_and(|(u, v)| safe.contains(&u) && safe.contains(&v))
                    })
                    .count();
                if let (Some((_, a)), Some((_, b))) = (samples[0].uv, samples[2].uv) {
                    height += ((a - b).abs().min(0.5) * 512.).round() as u32;
                }
                count(&samples)
            }),
    );
    (upper, (inner, height))
}

pub(super) fn resolve(
    study: &Study<'_>,
    image: &Image,
    camera: Camera,
    frame: &[Framing<'_>],
    target: &str,
) -> Result<Value> {
    let initial = complete(frame, target);
    let n = frame.iter().filter(|s| selected(s.id, target)).count();
    let mut ranked = BinaryHeap::new();
    let mut candidates = Vec::new();
    let mut traced = 0;
    let game = study.play.trip.game();
    let scene = &study.game.scene;
    if initial.whole < n as u32 {
        let trip = scene
            .expedition
            .then(|| Trip::new(game, image.seat))
            .transpose()?;
        for next in alternatives(camera).skip(1) {
            let lens = match &trip {
                Some(t) if !t.fighting() => next.road(t, scene.size, &scene.landmarks),
                _ => next.lens(
                    game.hunt().state(),
                    image.seat,
                    scene.size,
                    study.play.physics.as_ref(),
                ),
            };
            let (upper, priority) = rank(study, lens, Coverage::Project, target);
            let id = Reverse(candidates.len());
            candidates.push((next, lens));
            if upper > initial {
                ranked.push((upper, priority, id, false));
            }
        }
    }
    let mut best = initial;
    let mut views = 0;
    let mut proposal = None;
    // Each occlusion pass can only lower the projected score. Reinsert the
    // tighter bound so a cheaper, untested orbit can still win the next slot.
    while let Some((bound, _, Reverse(id), tested)) = ranked.pop() {
        if bound <= best || views >= REBUILDS {
            break;
        }
        let (next, lens) = candidates[id];
        if !tested {
            traced += 1;
            let (upper, priority) = rank(study, lens, Coverage::Terrain, target);
            if upper > best {
                ranked.push((upper, priority, Reverse(id), true));
            }
            continue;
        }
        let candidate = study.game.prepare(study.play, next, scene.size)?;
        views += 1;
        let (measured, _) = study.frame(&candidate);
        let value = complete(&measured, target);
        if value > best {
            best = value;
            proposal = Some((next, candidate.lens.record(), measured));
        }
    }
    let mut report = json!({
        "target":target, "subjects":n, "before":initial, "after":best,
        "orbits":candidates.len(),"traced":traced,"rebuilt":views,
        "status":if initial.whole==n as u32 {"already_clear"} else if best>initial {"improved"} else {"unchanged"},
    });
    if let Some((next, lens, subjects)) = proposal {
        report["camera"] = json!(next);
        report["lens"] = lens;
        report["predicted"] = json!(subjects);
    }
    Ok(report)
}
