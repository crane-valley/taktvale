//! Use the source camera for both outcomes, including when the tracked player moves.
mod contact;
use super::{
    Playback, Session, Stage, Validation, finish, frame, layers, open, publish, save, timing,
};
use crate::{
    Mode,
    branch::pair::{Pair, Variant},
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fmt::Write, fs, path::Path};
use taktvale_action::hunt::Decision;
use taktvale_bellback::math::Lens;

struct Review<'a> {
    game: &'a Session,
    stage: Stage,
    lens: Lens,
    boundary: u32,
    dir: &'a Path,
    cards: String,
}

fn observations(replay: &Playback, v: &Variant) -> (String, String, String) {
    let game = replay.trip.game();
    let state = game.state();
    let mut badge = String::new();
    if state.stage != taktvale_action::frontier::Stage::Encounter {
        let at = state.team[v.seat];
        for action in replay
            .activity
            .actions
            .iter()
            .filter(|a| a.slot as usize == v.seat)
        {
            write!(badge, "<strong>{:?}</strong>", action.effect).unwrap();
        }
        if badge.is_empty() {
            let label = if replay.activity.blocked[v.seat].is_some() {
                "Blocked"
            } else {
                "No interaction"
            };
            write!(badge, "<strong>{label}</strong>").unwrap();
        }
        let camp = state.camp;
        return (
            badge,
            format!("Warmth {}", at.warmth),
            format!(
                "<div><dt>Timber</dt><dd>{}</dd></div><div><dt>Stone</dt><dd>{}</dd></div><div><dt>Berries</dt><dd>{}</dd></div>",
                camp.timber, camp.stone, camp.berries
            ),
        );
    }
    for check in replay
        .checks
        .iter()
        .filter(|c| usize::from(c.candidate.target) == v.seat)
    {
        let result = match check.result {
            Decision::Dodged => "Dodge",
            Decision::Hit => "Hit",
            Decision::Miss => "Miss",
            Decision::AlreadyHit => "Already hit",
        };
        write!(badge, "<strong>{result}</strong>").unwrap();
    }
    if badge.is_empty() {
        badge.push_str("<strong>No incoming check</strong>");
    }
    let inputs = &v.report["manual"];
    (
        badge,
        format!("{} HP", game.hunt().state().members[v.seat].hp),
        format!(
            "<div><dt>Dealt</dt><dd>{}</dd></div><div><dt>Taken</dt><dd>{}</dd></div><div><dt>Dodges</dt><dd>{}</dd></div>",
            inputs["dealt"], inputs["received"], inputs["accepted"]["dodge"]
        ),
    )
}

fn timeline(pair: &Pair) -> String {
    let mut html = String::new();
    for row in pair.milestones.as_array().unwrap() {
        let name = row["event"].as_str().unwrap();
        let describe = |column: &str| {
            let Some(t) = row[column].as_u64() else {
                return "—".to_owned();
            };
            match row["subjects"][column]["slot"].as_u64() {
                Some(seat) => format!("{t} <small>P{}</small>", seat + 1),
                None => t.to_string(),
            }
        };
        let delta = match row["delta"].as_i64() {
            Some(0) => "0".into(),
            Some(d) => format!("{d:+}"),
            None => "—".into(),
        };
        let class =
            if row["left"] == row["right"] && row["subjects"]["left"] == row["subjects"]["right"] {
                "same"
            } else {
                "changed"
            };
        write!(html,r#"<tr class="{class}"><th scope="row">{name}</th><td>{}</td><td>{}</td><td>{}</td><td>{delta}</td></tr>"#,describe("source"),describe("left"),describe("right")).unwrap();
    }
    html
}

impl Review<'_> {
    fn record(&mut self, variant: &Variant, name: &str) -> Result<Value> {
        let scene = &self.game.scene;
        let mut replay = self.game.playback(&variant.take)?;
        replay.seek(&variant.take, self.boundary)?;
        let build = |mode| {
            self.game.compose(
                &replay,
                scene.camera,
                scene.size,
                mode,
                true,
                Some(self.lens),
            )
        };
        let image = build(Mode::Colour)?;
        let pixels = self
            .stage
            .capture_posed(&frame(scene, self.boundary, &image), layers(&image))?;
        let gpu = timing(&self.stage);
        let photo = format!("{name}.png");
        let png = save(&self.dir.join(&photo), scene.size, &pixels)?;
        let zones = build(Mode::Contact)?;
        let pixels = self.stage.capture(&frame(scene, self.boundary, &zones))?;
        let debug = format!("{name}-zones.png");
        let volume = save(&self.dir.join(&debug), scene.size, &pixels)?;
        let tape = format!("{name}.save.json");
        let script = format!("{name}.plan.json");
        publish(&self.dir.join(&tape), &variant.data)?;
        publish(&self.dir.join(&script), &variant.plan)?;
        let shown = variant.seat + 1;
        let (badge, state, stats) = observations(&replay, variant);
        let report = if replay.events.is_some() && !replay.checks.is_empty() {
            Some(
                variant
                    .take
                    .local()
                    .explain(self.boundary, false)
                    .map_err(anyhow::Error::msg)?,
            )
        } else {
            None
        };
        let card = report
            .as_ref()
            .map(|r| contact::card(r, variant.seat))
            .unwrap_or_default();
        let end = &variant.report["end"];
        let status = end["stage"].as_str().unwrap();
        write!(self.cards,r#"<article>
<header><h2>{name}</h2><div>{badge}</div><span>P{shown} · {state}</span></header>
<div class="pair"><img src="{photo}" alt="{name} view"><img src="{debug}" alt="{name} contact volumes"></div>
<dl>{stats}<div><dt>{status} · end</dt><dd>{}</dd></div></dl>
{card}
<footer><a href="{script}">Input plan</a><a href="{tape}">Replay</a></footer></article>"#,
        end["boundary"]).unwrap();
        Ok(
            json!({"frame":self.game.describe(&replay,&image),"report":variant.report,
            "file":photo,"png_sha256":png,"gpu":gpu,"save":tape,"plan":script,"contact":report,
            "zones":{"file":debug,"png_sha256":volume,"gpu":timing(&self.stage)}}),
        )
    }
}

pub(crate) fn write(mut game: Session, a: &str, b: &str, dir: &Path) -> Result<Value> {
    let pair = Pair::read(&game.take, a, b)?;
    let diff = &pair.inputs;
    let t = pair.boundary;
    let seat = pair.left.seat;
    game.scene.seat = seat;
    game.scene.indicators = true;
    let mut source = game.playback(&game.take)?;
    source.seek(&game.take, t)?;
    let lens = game
        .prepare(&source, game.scene.camera, game.scene.size)?
        .lens;
    let mut review = Review {
        stage: open(&game, Validation::Off)?,
        game: &game,
        lens,
        boundary: t,
        dir,
        cards: String::new(),
    };
    fs::create_dir(dir)?;
    let left = review.record(&pair.left, "left")?;
    let right = review.record(&pair.right, "right")?;
    let driver = finish(&mut review.stage)?;
    let first = &diff["first"];
    let button = |v: &Value| v["button"].as_str().unwrap_or("wait").to_ascii_uppercase();
    let summary = if first.is_null() {
        String::from("Same input rows in both plans")
    } else {
        let slot = first["seat"].as_u64().unwrap() + 1;
        let describe = |v: &Value| format!("{} ({}, {})", button(v), v["x"], v["z"]);
        format!(
            "First change at input {} · P{slot} · {} → {}",
            first["input"],
            describe(&first["left"]),
            describe(&first["right"])
        )
    };
    let note = if t == pair.left.at {
        String::new()
    } else {
        format!(
            "<p><strong>Early stop</strong> Showing the last shared boundary {t}. The source event was at {}.</p>",
            pair.left.at
        )
    };
    let page = include_str!("compare.html")
        .replace("{{note}}", &note)
        .replace("{{boundary}}", &t.to_string())
        .replace("{{summary}}", &summary)
        .replace(
            "{{setting}}",
            if game.scene.expedition {
                "Emberford · Trail"
            } else {
                "Bellback · Lake court"
            },
        )
        .replace("{{milestones}}", &timeline(&pair))
        .replace("{{start}}", &diff["from"].to_string())
        .replace("{{end}}", &diff["until_exclusive"].to_string())
        .replace("{{cards}}", &review.cards);
    let out = json!({"version":1,"take":game.take.identity(),"boundary":t,"seat":seat,
        "scene":game.scene,"wind":game.weather,"camera":lens.record(),
        "inputs":diff,"anchor":pair.left.at,"milestones":pair.milestones,"left":left,"right":right,"renderer":driver});
    publish(
        &dir.join("source.json"),
        &serde_json::to_vec(&game.take.recording)?,
    )?;
    publish(
        &dir.join("scene.json"),
        &serde_json::to_vec_pretty(&game.scene)?,
    )?;
    publish(
        &dir.join("wind.json"),
        &serde_json::to_vec_pretty(&game.weather)?,
    )?;
    publish(&dir.join("index.html"), page.as_bytes())?;
    publish(&dir.join("report.json"), &serde_json::to_vec_pretty(&out)?)?;
    Ok(out)
}
