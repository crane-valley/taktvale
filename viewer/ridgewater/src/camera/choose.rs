//! Rank camera angles against nearby bodies, tree silhouettes and the bank.
//! The full material and per-pixel occlusion still need a rendered check.
use super::*;
use crate::terrain::Tree;
use std::f32::consts::TAU;
const SUN: [f32; 3] = [-0.64, 0.32, -0.702];

pub(super) fn dimensions(kind: Kind) -> (f32, f32, f32) {
    match kind {
        Kind::Traveller => (5.35, 1.12, 0.79),
        Kind::Hart => (6.1, 1.34, 0.82),
        Kind::Boar => (3.84, 0.64, 0.6),
        Kind::Hare => (1.94, 0.386, 0.27),
    }
}

fn tree_cost(tree: &Tree, eye: V, to: V) -> f32 {
    let mask = V(to.0, 0., to.2);
    let t = ((tree.at - eye).dot(mask) / mask.dot(mask)).clamp(0., 1.);
    let local = eye + to * t - tree.at;
    let width = if local.1 < tree.height * 0.31 {
        0.052
    } else if tree.maple {
        0.32
    } else {
        0.22
    };
    if (0.0..=tree.height).contains(&local.1) && local.0.hypot(local.2) < tree.height * width + 0.11
    {
        8.
    } else {
        0.
    }
}
fn angle(chart: Chart, view: &View, subject: Actor, previous: Option<V>) -> Result<(Cue, V)> {
    let (distance, height, width) = dimensions(subject.body.kind);
    let feet = chart.feet(subject.at);
    let aim = feet + Y * height;
    let [x, z] = subject.body.heading;
    let facing = V(x as f32, 0., z as f32).unit();
    let others = view
        .actors()
        .iter()
        .filter(|b| b.body.id != subject.body.id)
        .filter_map(|b| {
            let (_, height, r) = dimensions(b.body.kind);
            let pos = chart.feet(b.at) + Y * height;
            ((pos - aim).length() < distance + r).then_some((pos, r))
        })
        .collect::<Vec<_>>();
    let trees = chart
        .grove()
        .into_iter()
        .filter(|tree| (tree.at - aim).length() < distance + 6.)
        .collect::<Vec<_>>();
    let mut best = None;
    let mut score = f32::INFINITY;
    for slope in [0.104, 0.347, 0.71] {
        for i in 0..24 {
            let side = Z.offset(TAU * i as f32 / 24.);
            let offset = (side + Y * slope).unit() * distance;
            let eye = aim + offset;
            if eye.1 < chart.height(eye.0, eye.2).max(0.) + 0.125 {
                continue;
            }
            let line = aim - eye;
            let look = side.dot(facing);
            let mut cost = (look - 0.37).abs() * 2.6 + slope * 1.5 + 0.53 * side.dot(vector(SUN));
            if look < 0. {
                cost += 2.6;
            }
            if let Some(last) = previous {
                cost += (1. - last.dot(side)) * 0.34;
            }
            for (pos, radius) in &others {
                let f = (*pos - eye).dot(line) / line.dot(line);
                if f > 0. && f < 2.2 {
                    let gap = (*pos - (eye + line * f)).length();
                    if f < 1. && gap < *radius {
                        cost += 19.;
                    }
                    // Even a second animal behind the target can appear to
                    // grow out of its back. Leave room for both silhouettes.
                    let span = *radius + width * f;
                    let overlap = (1. - gap / span).max(0.);
                    cost += overlap * overlap * if f < 1. { 9. } else { 3.2 };
                    if f < 0.44 && gap < *radius + f * distance * 0.49 {
                        cost += 1.2;
                    }
                }
            }
            for tree in &trees {
                cost += tree_cost(tree, eye, line);
            }
            for i in 1..=16 {
                let point = eye + (line - Y * height * 0.51) * (i as f32 / 16.);
                if chart.height(point.0, point.2).max(0.) > point.1 {
                    cost += 8.;
                }
            }
            if cost < score {
                score = cost;
                let cue = Cue {
                    tick: view.tick(),
                    subject: subject.body.id,
                    eye_m: (offset + Y * height).array(),
                    aim_m: [0., height, 0.],
                    fov_y: 36.,
                };
                best = Some((cue, side));
            }
        }
    }
    best.context("No camera above the terrain")
}

pub fn track(film: &Recording, id: u64, ticks: &str) -> Result<Script> {
    follow(
        film,
        id,
        ticks.split(',').map(|t| t.parse().map_err(Into::into)),
    )
}

pub(super) fn follow(
    film: &Recording,
    id: u64,
    ticks: impl Iterator<Item = Result<u32>>,
) -> Result<Script> {
    let mut cues = Vec::new();
    let mut last = None;
    for tick in ticks {
        let tick = tick?;
        ensure!(
            cues.len() < 8 && cues.last().is_none_or(|c: &Cue| c.tick < tick),
            "Choose one to eight increasing ticks"
        );
        let v = view_at(film, tick)?;
        let subject = actor(v, id)?;
        ensure!(
            distance(actor(v, observer_id(film))?, subject) <= NEAR,
            "Subject outside the 37 m camera range at tick {tick}"
        );
        let chart = Chart::around(subject.at, film.plan().seed);
        let (cue, side) = angle(chart, v, subject, last)?;
        last = Some(side);
        cues.push(cue);
    }
    let result = Script {
        version: 1,
        history_sha256: film.summary()["history_sha256"]
            .as_str()
            .unwrap()
            .to_owned(),
        size: [1280, 720],
        samples: 4,
        shadow_size: 2048,
        wind: Weather::default(),
        lighting: Light {
            toward_sun: SUN,
            sunlight: [2.80, 1.56, 0.73],
            sky: [0.34, 0.353, 0.468],
            ground: [0.253, 0.143, 0.131],
            mist: [0.66, 0.417, 0.516],
            density: 0.000149,
        },
        cues,
    };
    result.validate(film)?;
    Ok(result)
}
