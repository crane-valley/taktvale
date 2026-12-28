//! Headless, frame-specific composition checks for the camera used by a shot.
pub(super) mod check;
mod mesh;
mod suggest;
#[cfg(test)]
mod tests;

use crate::{
    Image, Playback, Session,
    arena::{self, Layer},
    scene::Camera,
};
use anyhow::{Result, ensure};
use mesh::{Hit, Index, Scenery};
use serde::Serialize;
use serde_json::{Value, json};
use taktvale_bellback::{
    journey::Trip,
    math::{Lens, V, Y, metres},
    mesh::Mesh,
};

const MARGIN: f32 = 0.035;

const POINTS: usize = 5;
const PROBES: [&str; POINTS] = ["low", "mid", "high", "negative_side", "positive_side"];

enum Span {
    Facing(f32),
    Fixed(V),
}

struct Subject {
    id: String,
    points: [V; 3],
    span: Span,
    skip: Option<Layer>,
}

impl Subject {
    fn samples(&self, lens: Lens) -> [V; POINTS] {
        let [low, mid, high] = self.points;
        let side = match self.span {
            Span::Facing(width) => lens.right * width,
            Span::Fixed(edge) => edge,
        };
        [low, mid, high, mid - side, mid + side]
    }
}

fn subjects(session: &Session, play: &Playback) -> Result<Vec<Subject>> {
    let game = play.trip.game();
    let fight = game.hunt().state();
    let mut result = Vec::new();
    let court = !session.scene.expedition || Trip::new(game, 0)?.fighting();
    for seat in 0..4 {
        let feet = if court {
            let feet = metres(fight.members[seat].body.feet().world(), [0; 3]);
            play.physics
                .as_ref()
                .map_or(feet, |sim| sim.tracking(seat, feet))
        } else {
            Trip::new(game, seat)?.feet()
        };
        result.push(Subject {
            id: format!("p{}", seat + 1),
            points: [0.28, 0.94, 1.58].map(|h| feet + Y * h),
            span: Span::Facing(0.3),
            skip: None,
        });
    }
    if court {
        let at = metres(fight.boss.at, [0; 3]);
        result.push(Subject {
            id: "guardian".into(),
            points: play
                .physics
                .as_ref()
                .and_then(|sim| sim.fallen_points())
                .unwrap_or_else(|| [0.65, 1.9, 3.2].map(|h| at + Y * h)),
            span: Span::Facing(1.5),
            skip: Some(Layer::Guardian),
        });
    }
    for mark in &session.scene.landmarks {
        if let Some(base) = mark.base(game.mission()) {
            let mid = mark.focal(base);
            let (span, high) = match mark.sail_half_span() {
                Some(side) => (Span::Fixed(side), mid + Y * side.length()),
                None => (Span::Facing(0.95), base + Y * mark.height()),
            };
            result.push(Subject {
                id: format!("mark:{}", mark.id),
                points: [base + Y * 1.5, mid, high],
                span,
                skip: Some(Layer::Landmark { at: mark.at }),
            });
        }
    }
    Ok(result)
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Depth,
    Outside,
    Border,
    Blocked,
    Clear,
}

#[derive(Serialize)]
struct Sample {
    point_m: [f32; 3],
    uv: Option<(f32, f32)>,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocker: Option<Hit>,
}

#[derive(Serialize)]
struct Framing<'a> {
    id: &'a str,
    clear: u8,
    samples: [Sample; POINTS],
}

#[derive(Clone, Copy)]
enum Coverage<'a> {
    Project,
    Terrain,
    Frame(&'a Index, &'a Mesh),
}

struct Study<'a> {
    game: &'a Session,
    play: &'a Playback,
    scenery: &'a Scenery,
    actors: Vec<Subject>,
}

impl Study<'_> {
    fn measure(&self, lens: Lens, coverage: Coverage, subject: &Subject) -> [Sample; POINTS] {
        subject.samples(lens).map(|point| {
            let uv = lens.project(point);
            let mut blocker = None;
            let status = match uv {
                None => Status::Depth,
                Some((x, y)) if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) => {
                    Status::Outside
                }
                Some((x, y)) => {
                    blocker = match coverage {
                        Coverage::Project => None,
                        Coverage::Terrain => self.scenery.hit(None, lens, point, subject.skip),
                        Coverage::Frame(index, mesh) => {
                            self.scenery
                                .hit(Some((index, mesh)), lens, point, subject.skip)
                        }
                    };
                    let inner = MARGIN..=1. - MARGIN;
                    if blocker.is_some() {
                        Status::Blocked
                    } else if !inner.contains(&x) || !inner.contains(&y) {
                        Status::Border
                    } else {
                        Status::Clear
                    }
                }
            };
            Sample {
                point_m: point.array(),
                uv,
                status,
                blocker,
            }
        })
    }

    fn frame<'a>(&'a self, image: &Image) -> (Vec<Framing<'a>>, usize) {
        let extra = Index::new(
            &image.models.data,
            [
                (Layer::Guardian, image.guardian_vertices),
                (Layer::Activity, image.scene_vertices),
            ],
        );
        let result = self
            .actors
            .iter()
            .map(|subject| {
                let samples =
                    self.measure(image.lens, Coverage::Frame(&extra, &image.models), subject);
                Framing {
                    id: &subject.id,
                    clear: count(&samples),
                    samples,
                }
            })
            .collect();
        (result, extra.triangles)
    }
}

fn count(samples: &[Sample]) -> u8 {
    samples.iter().filter(|p| p.status == Status::Clear).count() as u8
}

fn scenery(game: &Session) -> Result<Scenery> {
    let mut sections = Vec::new();
    let mesh = if game.scene.expedition {
        arena::expedition(
            &game.take.local().mission,
            &game.scene.landmarks,
            |layer, end| sections.push((layer, end)),
        )?
    } else {
        let court = arena::court();
        sections.push((Layer::Court, court.count()));
        court
    };
    let index = Index::new(&mesh.data, sections);
    Ok(Scenery { mesh, index })
}

pub(super) fn run(
    game: &Session,
    play: &Playback,
    image: &Image,
    camera: Camera,
    target: Option<&str>,
) -> Result<Value> {
    let actors = subjects(game, play)?;
    if let Some(id) = target {
        ensure!(
            matches!(id, "party" | "all") || actors.iter().any(|s| s.id == id),
            "Unknown sight target {id} at this boundary"
        );
    }
    let study = Study {
        game,
        play,
        actors,
        scenery: &scenery(game)?,
    };
    let (frame, live) = study.frame(image);
    let mut report = json!({
        "version":1, "margin":MARGIN,
        "static_triangles":study.scenery.index.triangles, "activity_triangles":live,
        "space":"den_relative_m", "probes":PROBES, "sampling":"undeformed_cpu_mesh", "subjects":frame,
    });
    if let Some(id) = target {
        report["proposal"] = suggest::resolve(&study, image, camera, &frame, id)?;
    }
    Ok(report)
}
