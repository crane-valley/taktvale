//! Finder markings stay in the preview. The saved photographs use the
//! very same cameras and pose data with an empty overlay.
use super::*;
use crate::math::{V, Y};
use crate::mesh::Mesh;
#[path = "../../../src/expedition/shell/panel.rs"]
mod panel;
use panel::Panel;

const INK: u32 = 0x0e201f;
const PAPER: u32 = 0xfff5df;
const LICHEN: u32 = 0xa8e9c6;
const BRASS: u32 = 0xffce87;
const PEACH: u32 = 0xffaa82;

fn aim(p: &mut Panel, c: u32) {
    for dx in [-1., 1.] {
        for dy in [-1., 1.] {
            let a = 640. + dx * 108.;
            let b = 360. + dy * 77.;
            for (w, colour) in [(3.2, INK), (1.8, c)] {
                p.line([a, b], [a - dx * 15., b], w, colour);
                p.line([a, b], [a, b - dy * 15.], w, colour);
            }
        }
    }
}

fn prompts(p: &mut Panel) {
    p.plaque(328., 118., 624., 462.);
    p.text(362., 151., 18., "FIELD CONTROLS", BRASS);
    for (i, (key, item)) in [
        ("LEFT RIGHT", "Previous or next view"),
        ("HOME / END", "First or last view"),
        ("F", "Next change of motion"),
        ("TAB / B", "Next or previous subject"),
        ("A D / W S", "Orbit / elevation"),
        ("Q E / WHEEL", "Wider or closer"),
        ("C", "Reset this lens"),
        ("R", "Restart the assignment"),
        ("T", "Find your subject"),
        ("SPACE", "Keep this moment"),
        ("BACKSPACE", "Reframe last shot"),
        ("H", "Close controls"),
        ("ENTER / ESC", "Finish / save and leave"),
    ]
    .iter()
    .enumerate()
    {
        let y = 193. + i as f32 * 29.;
        p.text(362., y, 14., key, LICHEN);
        p.text(551., y, 14., item, PAPER);
    }
}

pub fn draw(trip: &Trip, help: bool, hint: Option<&str>) -> Result<Mesh> {
    let mut p = Panel {
        mesh: Mesh::default(),
        scale: trip.camera.size[0] as f32 / 1280.,
    };
    let cue = trip.cue();
    let now = trip.actor()?;
    let n = trip.taken.len();
    let count = trip.brief.shots.len();
    let fit = trip.fit()?;
    let (verb, color) = match fit {
        Fit::Ready => ("SPACE   TAKE PHOTO", LICHEN),
        Fit::Early => ("RIGHT   ADVANCE   F   CHANGE", BRASS),
        Fit::Late => ("RETURN TO AN EARLIER VIEW", PEACH),
        Fit::Motion => ("F   FIND A NEW MOTION", BRASS),
        Fit::Kind => ("T   FIND THE SPECIES", BRASS),
        Fit::Subject => ("T   RETURN TO YOUR SUBJECT", PEACH),
        Fit::Distant => ("MOVE ALONG THE TRAIL", BRASS),
        Fit::Outside => ("C   RECENTER", PEACH),
        Fit::Complete => ("ENTER   SAVE THE ALBUM", LICHEN),
    };
    aim(&mut p, if fit == Fit::Ready { LICHEN } else { PAPER });
    let title = match trip.brief.shots.get(n) {
        Some(shot) => format!("{:?}  /  {:?}", trip.brief.kind, shot.motion),
        None => "TRAIL COMPLETE".to_string(),
    };
    p.plaque(24., 24., 316., 91.);
    p.rect([24., 34., 3., 71.], BRASS, 1.);
    p.text(
        42.,
        39.,
        12.,
        if trip.complete() {
            "PHOTOS KEPT"
        } else {
            "NEXT PHOTO"
        },
        BRASS,
    );
    p.text(240., 39., 12., &format!("{n:02} / {count:02}"), PAPER);
    p.text(
        42.,
        66.,
        if title.len() > 16 { 15. } else { 17. },
        &title,
        PAPER,
    );
    let cell = 280. / count as f32;
    for i in 0..count {
        let c = if i < n {
            LICHEN
        } else if i == n {
            BRASS
        } else {
            0x55615c
        };
        p.rect([42. + cell * i as f32, 96., cell - 4., 3.], c, 1.);
    }
    p.plaque(964., 24., 292., 91.);
    let actor = format!("NOW  {:?} / {:?}", now.body.kind, now.body.motion);
    p.text(982., 39., 12., &actor, PAPER);
    let eye = camera::actor(trip.view(), camera::observer_id(trip.film))?;
    let distance = (camera::distance(eye, now) as f64).sqrt() / 4096.;
    p.text(
        982.,
        66.,
        12.,
        &format!("ID {}   {:.1} M", cue.subject, distance),
        LICHEN,
    );
    p.text(
        982.,
        89.,
        12.,
        &format!("TICK {:05}   FOV {:02.0}", cue.tick, cue.fov_y),
        BRASS,
    );
    let first = trip.film.views()[0].tick();
    let span = (trip.film.views().last().unwrap().tick() - first).max(1) as f32;
    let x = |t| 48. + 1184. * ((t - first) as f32 / span);
    p.plaque(24., 610., 1232., 88.);
    p.text(48., 628., 15., verb, color);
    let status = if let Some(hint) = hint {
        hint.to_owned()
    } else if !trip.notice.is_empty() {
        trip.notice.to_owned()
    } else if let Some(shot) = trip.brief.shots.get(n) {
        let low = trip
            .taken
            .last()
            .map(|c| c.tick + trip.brief.min_gap_ticks)
            .unwrap_or(first)
            .max(shot.from.unwrap_or(first));
        let high = shot
            .through
            .unwrap_or(trip.film.views().last().unwrap().tick());
        let high = high.min(trip.film.views().last().unwrap().tick());
        if low > high {
            if n == 0 {
                "NO VIEWS IN RANGE"
            } else {
                "BACKSPACE   RETAKE EARLIER"
            }
            .to_string()
        } else {
            format!("TICK {low}-{high}   {} M", trip.brief.radius_m)
        }
    } else {
        "ALL SHOTS KEPT".to_owned()
    };
    p.text(
        470.,
        630.,
        12.,
        &status,
        if trip.notice == "MISSED" {
            PEACH
        } else {
            PAPER
        },
    );
    p.text(848., 630., 12., "LEFT RIGHT   VIEW    H   CONTROLS", PAPER);
    p.rect([48., 670., 1184., 2.], 0x7c877e, 1.);
    if cue.tick > first {
        p.rect([48., 670., x(cue.tick) - 48., 2.], BRASS, 1.);
    }
    for shot in &trip.taken {
        let r = x(shot.tick);
        p.quad(
            [[r, 662.], [r + 6., 670.], [r, 678.], [r - 6., 670.]],
            LICHEN,
            1.,
        );
    }
    p.rect([x(cue.tick) - 1., 659., 2., 24.], PAPER, 1.);
    if help {
        prompts(&mut p)
    }
    Ok(p.mesh)
}
