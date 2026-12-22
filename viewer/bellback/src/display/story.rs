//! Local, script-free evidence. Only checked identifiers and typed game data
//! enter the markup. The JSON retains every candidate, including rejected ones.
use super::Playback;
use crate::scene::Shot;
use std::fmt::Write;
use taktvale_action::hunt::{ADVERSARY, Check, Decision};

#[derive(Default)]
pub(super) struct Album {
    frames: String,
    tabs: String,
    missing: String,
    count: u32,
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

impl Album {
    pub(super) fn skip(&mut self, id: &str, missing: bool) {
        let cause = if missing {
            "No recorded event"
        } else {
            "Outside the encounter"
        };
        write!(self.missing, "<li>{id} · {cause}</li>").unwrap();
    }
    pub(super) fn push(&mut self, shot: &Shot, play: &Playback) {
        self.count += 1;
        let id = &shot.id;
        let t = play.boundary();
        let number = self.count;
        let hp = play.trip.game().hunt().state().boss.hp;
        write!(
            self.tabs,
            r##"<a href="#frame-{id}"><b>{number:02}</b> {id}</a>"##
        )
        .unwrap();
        let out = &mut self.frames;
        write!(out,r#"<section id="frame-{id}"><header><h2><b>{number:02}</b> {id}</h2><p>Boundary <strong>{t}</strong> · Guardian <strong>{hp} HP</strong></p></header>"#).unwrap();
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
            album.push(shot, &play);
        }
        album.skip("lost", true);
        let html = album.html();
        assert!(html.contains("42 damage") && html.contains("P1 → Guardian · Crown"));
        assert_eq!(html.matches("src=\"zones-").count(), 1);
        assert_eq!(html.matches("src=\"shot-").count(), 6);
        assert!(html.contains("lost · No recorded event") && !html.contains("{{"));
        Ok(())
    }
}
