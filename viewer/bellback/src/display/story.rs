//! Local, script-free evidence. Only checked identifiers and typed game data
//! enter the markup. The JSON retains every candidate, including rejected ones.
use super::Playback;
use crate::{scene::Shot, take::Moment};
use std::fmt::Write;
use taktvale_action::frontier::Stage;
use taktvale_action::hunt::{ADVERSARY, Check, Decision};

#[derive(Default)]
pub(super) struct Album {
    frames: String,
    tabs: String,
    missing: String,
    count: u32,
    expedition: bool,
}
fn seat(slot: u8) -> String {
    if slot == ADVERSARY {
        "Guardian".into()
    } else {
        format!("P{}", slot + 1)
    }
}

fn check(out: &mut String, c: &Check) {
    let candidate = c.candidate;
    let reason = match c.result {
        Decision::Hit => format!("{} damage", candidate.damage),
        Decision::Miss => "Out of reach".to_owned(),
        Decision::Dodged => "Dodged".to_owned(),
        Decision::AlreadyHit => "Already hit in this window".to_owned(),
    };
    let distance = (c.distance_squared as f64).sqrt() / 4096.;
    let threshold = (c.threshold_squared as f64).sqrt() / 4096.;
    write!(out,"<li><strong>{} → {} · {:?}</strong> {reason} <small>Centre distance {distance:.3} m · combined radius {threshold:.3} m</small></li>",
        seat(candidate.attacker),seat(candidate.target),candidate.zone).unwrap();
}

pub(super) fn summary(play: &Playback) -> String {
    let g = play.trip.game();
    let camp = g.state().camp;
    match g.state().stage {
        Stage::Won => "Seal delivered".into(),
        Stage::Frozen => "Expedition frozen".into(),
        Stage::Encounter => format!("Guardian {} HP", g.hunt().state().boss.hp),
        Stage::Return => "Take the seal to the beacon".into(),
        Stage::Explore if camp.fire => "Hearth alight".into(),
        Stage::Explore if camp.gear => "Gear forged".into(),
        Stage::Explore => format!(
            "Timber {} · Stone {} · Berries {}",
            camp.timber, camp.stone, camp.berries
        ),
    }
}

impl Album {
    pub(super) fn new(expedition: bool) -> Self {
        Self {
            expedition,
            ..Self::default()
        }
    }

    pub(super) fn skip(&mut self, id: &str, missing: bool, other_map: bool) {
        let cause = if other_map {
            "Another map"
        } else if missing {
            "No recorded event"
        } else if self.expedition {
            "Outside the recording"
        } else {
            "Outside the encounter"
        };
        write!(self.missing, "<li>{id} · {cause}</li>").unwrap();
    }
    pub(super) fn push(&mut self, shot: &Shot, play: &Playback, subject: Option<Moment>) {
        self.count += 1;
        let id = &shot.id;
        let t = play.boundary();
        let number = self.count;
        let status = summary(play);
        let caption = subject
            .map(|a| {
                let place = &play.trip.game().mission().land.sites[a.site];
                format!(
                    "<p>Action at {at} · P{seat} · {kind:?} · {name}</p>",
                    at = a.boundary,
                    seat = a.slot + 1,
                    kind = place.kind,
                    name = place.id
                )
            })
            .unwrap_or_default();
        write!(
            self.tabs,
            r##"<a href="#frame-{id}"><b>{number:02}</b> {id}</a>"##
        )
        .unwrap();
        let out = &mut self.frames;
        write!(out,r#"<section id="frame-{id}"><header><h2><b>{number:02}</b> {id}</h2><p>Boundary <strong>{t}</strong> · <strong>{status}</strong></p></header>{caption}"#).unwrap();
        if !play.checks.is_empty() {
            write!(out,r#"<input type="checkbox" id="show-{id}"><label for="show-{id}">Show contact volumes</label>"#).unwrap();
        }
        write!(
            out,
            r#"<div class="pictures"><img src="shot-{id}.png" alt="{id} at boundary {t}">"#
        )
        .unwrap();
        if !play.checks.is_empty() {
            write!(
                out,
                r#"<img src="zones-{id}.png" alt="Collision geometry at boundary {t}">"#
            )
            .unwrap();
        }
        out.push_str("</div>");
        if !play.checks.is_empty() {
            out.push_str("<ul>");
            for c in &play.checks {
                check(out, c);
            }
            out.push_str("</ul>");
        }
        out.push_str("</section>\n");
    }
    pub(super) fn html(&self) -> String {
        include_str!("story.html")
            .replace(
                "{{title}}",
                if self.expedition {
                    "Emberford · The trail"
                } else {
                    "Bellback · Lake court"
                },
            )
            .replace(
                "{{subtitle}}",
                if self.expedition {
                    "Expedition replay"
                } else {
                    "Combat replay"
                },
            )
            .replace("{{links}}", &self.tabs)
            .replace("{{frames}}", &self.frames)
            .replace("{{missing}}", &self.missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scene, Source, Take, scene};
    #[test]
    fn diagnostics_match_the_actual_hit() -> anyhow::Result<()> {
        let take = Take::load(&Source::Sample)?;
        let mut play = Playback::new(&take)?;
        let scene = Scene::read(scene::DEFAULT.as_bytes())?;
        let mut album = Album::default();
        for shot in &scene.shots {
            play.seek(&take, shot.resolve(&take.marks).unwrap())?;
            album.push(shot, &play, None);
        }
        album.skip("lost", true, false);
        let html = album.html();
        assert!(html.contains("42 damage") && html.contains("P1 → Guardian · Crown"));
        assert_eq!(html.matches("src=\"zones-").count(), 1);
        assert!(html.contains("src=\"shot-collapse.png\""));
        assert_eq!(html.matches("src=\"shot-").count(), scene.shots.len());
        for shot in &scene.shots {
            let source = format!("src=\"shot-{}.png\"", shot.id);
            assert_eq!(html.matches(&source).count(), 1);
        }
        assert!(html.contains("lost · No recorded event") && !html.contains("{{"));
        Ok(())
    }
}
