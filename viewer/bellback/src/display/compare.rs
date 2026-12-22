//! Use the source camera for both outcomes, including when the tracked player moves.
use super::{
    Playback, Session, Stage, Validation, finish, frame, open, pose, publish, save, timing,
};
use crate::{Mode, branch::pair::Variant, bytes};
use anyhow::Result;
use serde_json::{Value, json};
use std::{fmt::Write, fs, path::Path};
use taktvale_action::hunt::Decision;
use taktvale_bellback::math::Lens;

struct Review<'a> {
    game: &'a Session,
    stage: Stage,
    lens: Lens,
    dir: &'a Path,
    cards: String,
}

impl Review<'_> {
    fn record(&mut self, variant: Variant, name: &str) -> Result<Value> {
        let scene = &self.game.scene;
        let mut replay = Playback::new(&variant.take)?;
        replay.seek(&variant.take, variant.at)?;
        let mut image = self
            .game
            .build(&replay, scene.camera, scene.size, Mode::Colour, true)?;
        image.lens = self.lens;
        let pixels = self
            .stage
            .capture_posed(&frame(scene, variant.at, &image), pose(&image))?;
        let gpu = timing(&self.stage);
        let photo = format!("{name}.png");
        let png = save(&self.dir.join(&photo), scene.size, &pixels)?;
        let mut zones = self
            .game
            .build(&replay, scene.camera, scene.size, Mode::Contact, true)?;
        zones.lens = self.lens;
        let pixels = self.stage.capture(&frame(scene, variant.at, &zones))?;
        let debug = format!("{name}-zones.png");
        let volume = save(&self.dir.join(&debug), scene.size, &pixels)?;
        let tape = format!("{name}.save.json");
        let script = format!("{name}.plan.json");
        publish(&self.dir.join(&tape), &variant.data)?;
        publish(&self.dir.join(&script), &variant.plan)?;
        let player = replay.trip.game().hunt().state().members[variant.seat];
        let evidence = &variant.report;
        let inputs = &evidence["manual"];
        let health = player.hp;
        let shown = variant.seat + 1;
        let status = evidence["end"]["stage"].as_str().unwrap();
        let mut decisions = String::new();
        for check in replay
            .checks
            .iter()
            .filter(|c| usize::from(c.candidate.target) == variant.seat)
        {
            let result = match check.result {
                Decision::Dodged => "Dodge",
                Decision::Hit => "Hit",
                Decision::Miss => "Miss",
                Decision::AlreadyHit => "Already hit",
            };
            write!(decisions, "<strong>{result}</strong>").unwrap();
        }
        if decisions.is_empty() {
            decisions.push_str("<strong>No incoming check</strong>");
        }
        write!(self.cards,r#"<article>
<header><h2>{name}</h2><div>{decisions}</div><span>P{shown} · {health} HP</span></header>
<div class="pair"><img src="{photo}" alt="{name} encounter"><img src="{debug}" alt="{name} contact volumes"></div>
<dl><div><dt>Dealt</dt><dd>{}</dd></div><div><dt>Taken</dt><dd>{}</dd></div><div><dt>Dodges</dt><dd>{}</dd></div><div><dt>{status} · end</dt><dd>{}</dd></div></dl>
<footer><a href="{script}">Input plan</a><a href="{tape}">Replay</a></footer></article>"#,
        inputs["dealt"],inputs["received"],inputs["accepted"]["dodge"],evidence["end"]["boundary"]).unwrap();
        Ok(
            json!({"frame":self.game.describe(&replay,&image),"report":variant.report,
            "file":photo,"png_sha256":png,"gpu":gpu,"save":tape,"plan":script,
            "zones":{"file":debug,"png_sha256":volume,"gpu":timing(&self.stage)}}),
        )
    }
}

pub(crate) fn write(mut game: Session, a: &str, b: &str, dir: &Path) -> Result<Value> {
    let left = Variant::new(&game.take, bytes(a, 16384)?)?;
    let right = Variant::new(&game.take, bytes(b, 16384)?)?;
    let diff = left.compare(&right)?;
    let t = left.at;
    let seat = left.seat;
    game.scene.seat = seat;
    game.scene.indicators = true;
    let mut source = Playback::new(&game.take)?;
    source.seek(&game.take, t)?;
    let lens = game
        .scene
        .camera
        .lens(source.trip.game().hunt().state(), seat, game.scene.size);
    let mut review = Review {
        stage: open(&game, Validation::Off)?,
        game: &game,
        lens,
        dir,
        cards: String::new(),
    };
    fs::create_dir(dir)?;
    let left = review.record(left, "left")?;
    let right = review.record(right, "right")?;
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
    let page = include_str!("compare.html")
        .replace("{{boundary}}", &t.to_string())
        .replace("{{summary}}", &summary)
        .replace("{{start}}", &diff["from"].to_string())
        .replace("{{end}}", &diff["until_exclusive"].to_string())
        .replace("{{cards}}", &review.cards);
    let out = json!({"version":1,"take":game.take.identity(),"boundary":t,"seat":seat,
        "scene":game.scene,"wind":game.weather,"camera":lens.record(),
        "inputs":diff,"left":left,"right":right,"renderer":driver});
    publish(
        &dir.join("source.json"),
        &serde_json::to_vec(&game.take.tape)?,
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
