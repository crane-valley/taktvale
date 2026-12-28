//! Keep the original focus. A single orbit must pass the entire requested window.
use super::{Coverage, Frame, Rule, Study, Visit, measure};
use crate::{Camera, Mode, sight::suggest};
use anyhow::Result;
use taktvale_bellback::journey::Trip;

const SHORTLIST: usize = 4;

pub(super) struct Proposal {
    pub camera: Camera,
    pub frames: Vec<Frame>,
}

fn change(a: Camera, b: Camera) -> f32 {
    let yaw = (a.azimuth - b.azimuth).abs().rem_euclid(360.);
    yaw.min(360. - yaw)
        + (a.elevation - b.elevation).abs()
        + (a.fov - b.fov).abs()
        + 2. * ((a.height - b.height).abs() + (a.distance - b.distance).abs())
}

pub(super) fn shortlist(
    study: &Study<'_>,
    camera: Camera,
    seat: usize,
    rule: &Rule,
) -> Result<Vec<Proposal>> {
    let game = study.game;
    let trip = game
        .scene
        .expedition
        .then(|| Trip::new(study.play.trip.game(), seat))
        .transpose()?;
    let mut choices: Vec<_> = suggest::alternatives(camera)
        .skip(1)
        .filter(|c| c.check().is_ok())
        .collect();
    choices.sort_by(|a, b| change(camera, *a).total_cmp(&change(camera, *b)));
    let mut list = Vec::new();
    for next in choices {
        let lens = game.frame_lens(
            study.play,
            next,
            game.scene.size,
            seat,
            trip.as_ref(),
            Mode::Colour,
        )?;
        // Static occlusion can only remove projected probes. Defer expensive
        // activity rebuilds until the static bounds pass for every subject.
        if [Coverage::Project, Coverage::Terrain]
            .into_iter()
            .all(|mode| {
                rule.subjects.iter().all(|goal| {
                    study
                        .actors
                        .iter()
                        .find(|a| a.id == goal.id)
                        .is_some_and(|a| {
                            super::super::count(&study.measure(lens, mode, a)) >= goal.min_clear
                        })
                })
            })
        {
            list.push(Proposal {
                camera: next,
                frames: Vec::new(),
            });
            if list.len() == SHORTLIST {
                break;
            }
        }
    }
    Ok(list)
}

pub(super) fn verify(
    study: &Study<'_>,
    rule: &Rule,
    visit: Visit,
    list: &mut Vec<Proposal>,
) -> Result<usize> {
    let mut count = 0;
    let mut kept = Vec::with_capacity(list.len());
    for mut item in list.drain(..) {
        count += 1;
        let (frame, _) = measure(study, rule, visit, item.camera)?;
        if frame.ok {
            item.frames.push(frame);
            kept.push(item);
            if Some(&visit.offset) == rule.offsets.last() {
                break;
            }
        }
    }
    *list = kept;
    Ok(count)
}
