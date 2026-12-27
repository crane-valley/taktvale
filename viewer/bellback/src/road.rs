//! The board previews a verified depot. An outing reserves nothing until
//! the player returns with a replayable delivery.
pub(super) mod draft;
mod files;
pub(crate) mod game;
mod party;
#[cfg(test)]
mod tests;

use crate::{Playback, Scene, Take, branch::Control, digest};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use taktvale_action::frontier::{
    Stage,
    campaign::{Book, MAX_CHAPTERS, Progress},
    crew::Recording,
    world::WorldSave,
};

pub(crate) struct Road<'a> {
    progress: Progress<'a>,
    pub status: Value,
    index: usize,
    held: Option<WorldSave>,
    attempt: u32,
    pub failed: bool,
}

impl<'a> Road<'a> {
    pub(crate) fn new(progress: Progress<'a>) -> Self {
        let (status, index) = Self::choices(&progress);
        Self {
            progress,
            status,
            index,
            held: None,
            attempt: 0,
            failed: false,
        }
    }
    fn choices(progress: &Progress<'_>) -> (Value, usize) {
        let status = progress.status();
        let index = status["next"]
            .as_array()
            .unwrap()
            .iter()
            .position(|c| c["ready"] == true)
            .unwrap_or(0);
        (status, index)
    }
    pub fn choice(&self) -> Option<&Value> {
        self.status["next"].get(self.index)
    }
    fn id(&self) -> Option<&str> {
        self.choice()?.get("id")?.as_str()
    }
    pub fn select(&mut self, id: &str) -> Result<()> {
        ensure!(
            self.held.is_none() || self.id() == Some(id),
            "Resume the held chapter first"
        );
        self.index = self.status["next"]
            .as_array()
            .unwrap()
            .iter()
            .position(|c| c["id"] == id)
            .with_context(|| format!("No next chapter named {id}"))?;
        Ok(())
    }
    #[cfg(any(test, all(windows, target_arch = "x86_64")))]
    pub fn cycle(&mut self, forward: bool) -> bool {
        let count = self.status["next"].as_array().unwrap().len();
        if count < 2 || self.held.is_some() {
            return false;
        }
        self.index = (self.index + if forward { 1 } else { count - 1 }) % count;
        true
    }
    fn hold(&mut self, save: WorldSave) -> Result<()> {
        let start = self
            .progress
            .start(self.id().context("Campaign already complete")?)
            .map_err(anyhow::Error::msg)?;
        let actual = save.verify().map_err(anyhow::Error::msg)?;
        ensure!(
            !actual.game().finished()
                && actual.anchor() == start.anchor()
                && actual.first_tick() == start.first_tick()
                && save.expedition().mission
                    == start
                        .save()
                        .map_err(anyhow::Error::msg)?
                        .expedition()
                        .mission,
            "Checkpoint is not an active departure from this depot"
        );
        self.held = Some(save);
        Ok(())
    }
    fn ticket(&self) -> Result<Take> {
        let save = match &self.held {
            Some(s) => s.clone(),
            None => self
                .progress
                .start(self.id().context("Campaign already complete")?)
                .and_then(|w| w.save())
                .map_err(anyhow::Error::msg)?,
        };
        Take::from_recording(Recording::Placed(save), true)
    }
    pub fn departure(&self) -> Result<(Take, Playback)> {
        self.departure_with(Playback::new)
    }

    pub fn departure_with(
        &self,
        playback: impl FnOnce(&Take) -> Result<Playback>,
    ) -> Result<(Take, Playback)> {
        let take = self.ticket()?;
        let mut tape = playback(&take)?;
        tape.seek(&take, take.local().tick)?;
        Ok((take, tape))
    }
    pub fn store(
        &mut self,
        directory: &Path,
        take: &Take,
        tape: &Playback,
        control: &Control,
    ) -> Result<()> {
        let (report, data) = control.result(take, tape)?;
        let game = tape.trip.game();
        self.accept(
            directory,
            take,
            &report,
            &data,
            game.finished().then_some(game.state().stage),
        )
    }
    fn accept(
        &mut self,
        directory: &Path,
        take: &Take,
        report: &Value,
        data: &[u8],
        outcome: Option<Stage>,
    ) -> Result<()> {
        let save = WorldSave::read(data).map_err(anyhow::Error::msg)?;
        let Some(stage) = outcome else {
            return self.hold(save);
        };
        let id = self.id().context("Missing chapter")?.to_owned();
        self.failed = stage != Stage::Won;
        if !self.failed {
            self.progress.claim(&id, save).map_err(anyhow::Error::msg)?;
            (self.status, self.index) = Self::choices(&self.progress);
        }
        self.held = None;
        self.attempt = self.attempt.checked_add(1).context("Attempt limit")?;
        let leg = directory.join(format!("attempt-{:02}-{id}", self.attempt));
        std::fs::create_dir(&leg)?;
        files::write(&leg, "start.json", &serde_json::to_vec(&take.recording)?)?;
        files::write(&leg, "save.json", data)?;
        files::write(&leg, "report.json", &serde_json::to_vec(report)?)?;
        files::write(&leg, "progress.json", &self.progress.encode())
    }
    pub fn report(&self) -> Value {
        let mut summary = self.status.clone();
        summary["board"] = json!({"selected":self.id(),"held_at":self.held.as_ref().map(|s| s.expedition().tick),
          "attempts":self.attempt,"lost_last_attempt":self.failed});
        summary
    }
    pub fn close(&self, directory: &Path) -> Result<Value> {
        let active = if let Some(s) = &self.held {
            let data = serde_json::to_vec(s)?;
            files::write(directory, "active.json", &data)?;
            Some(digest(&data))
        } else {
            None
        };
        let resume = files::Resume {
            version: 1,
            head: self.status["head"].as_str().unwrap().into(),
            selected: self.id().map(str::to_owned),
            active_sha256: active,
        };
        files::write(directory, "progress.json", &self.progress.encode())?;
        files::write(directory, "resume.json", &serde_json::to_vec(&resume)?)?;
        Ok(self.report())
    }
}

pub(crate) struct Tour<'a> {
    pub legs: Vec<&'a str>,
    pub stop: Option<u32>,
}
impl<'a> Tour<'a> {
    fn read(route: &'a str, stop: Option<u32>) -> Result<Self> {
        let legs: Vec<_> = route.split(',').take(MAX_CHAPTERS + 1).collect();
        ensure!(
            legs.len() <= MAX_CHAPTERS && !legs.iter().any(|s| s.is_empty()),
            "Expected a comma-separated route"
        );
        Ok(Self { legs, stop })
    }
    pub fn target(&self, i: usize, start: u32) -> Result<Option<u32>> {
        let stop = self.stop.filter(|_| i + 1 == self.legs.len());
        ensure!(
            stop.is_none_or(|t| t > start),
            "Stop after boundary {start}"
        );
        Ok(stop)
    }
}

fn practice(mut road: Road<'_>, tour: &Tour<'_>, seat: usize, out: &Path) -> Result<Value> {
    for (i, id) in tour.legs.iter().enumerate() {
        road.select(id)?;
        let (take, mut tape) = road.departure()?;
        let mut control = Control::begin(&tape, seat, true)?;
        let stop = tour.target(i, tape.boundary())?;
        if i == 0 {
            std::fs::create_dir(out)?
        }
        while control.active(&tape) && Some(tape.boundary()) != stop {
            control.turn(&mut tape, None)?;
        }
        ensure!(
            stop.is_none() || control.active(&tape),
            "Choose a stop before the end of the chapter"
        );
        road.store(out, &take, &tape, &control)?;
        if road.failed {
            break;
        }
    }
    let mut report = road.close(out)?;
    report["ok"] = json!(!road.failed);
    Ok(report)
}

pub fn run(args: &[String]) -> Result<Value> {
    let [op, project, tail @ ..] = args else {
        bail!(
            "road new|check FOLDER, road build OUTLINE NEW.tvg, road open GAME ID, road outfit BRIEF PIER OUTLINE NEW, road refit WORLD STOREHOUSE_ID OUTLINE, road passage --port PORT SAVE or road inspect|preview|play|practice|tour|host|join|drill PROJECT ..."
        )
    };
    if op == "build" {
        return game::build(project, tail);
    }
    if op == "outfit" {
        return game::outfit::run(Path::new(project), tail);
    }
    if op == "refit" {
        return game::refit::run(Path::new(project), tail);
    }
    if op == "passage" {
        return game::passage::run(Path::new(project), tail);
    }
    if op == "open" {
        let [id] = tail else {
            bail!("Use road open GAME ID")
        };
        return game::launch(Path::new(project), Some(id));
    }
    if matches!(op.as_str(), "new" | "check") {
        let phases = op == "new" && matches!(tail, [flag] if flag == "--phases");
        ensure!(
            tail.is_empty() || phases,
            "Use road new NEW_FOLDER [--phases] or road check FOLDER"
        );
        return draft::run(op, Path::new(project), phases);
    }
    let bundled = project == "--game";
    let (project, digest, mut rest) = if bundled || project == "--book" {
        let [file, id, tail @ ..] = tail else {
            bail!("Use --book FILE ID or --game FILE ID before the road arguments")
        };
        (file, Some(id), tail)
    } else {
        (project, None, tail)
    };
    let mut route = None;
    if matches!(op.as_str(), "practice" | "tour") {
        let (path, tail) = rest.split_first().context("Expected a route")?;
        route = Some(path.as_str());
        rest = tail;
    }
    let connection = match op.as_str() {
        "host" | "join" => {
            let [chapter, port, number, tail @ ..] = rest else {
                bail!("Expected chapter, port, seat count or slot and new journey folder")
            };
            rest = tail;
            Some((
                chapter,
                party::Connection::Socket {
                    op,
                    port,
                    number,
                    listen: None,
                },
            ))
        }
        "drill" => {
            let (chapter, tail) = rest.split_first().context("Expected a chapter")?;
            rest = tail;
            Some((chapter, party::Connection::Drill))
        }
        _ => None,
    };
    let mut output = None;
    match op.as_str() {
        "inspect" => {}
        "play" | "practice" | "tour" | "preview" | "host" | "join" | "drill" => {
            let (dir, tail) = rest.split_first().context("Expected a new output path")?;
            ensure!(!dir.starts_with("--"), "Expected a new output path");
            output = Some(Path::new(dir));
            rest = tail;
        }
        _ => bail!("Unknown road command"),
    }
    let (mut from, mut resume, mut select, mut scene, mut stop) = (None, None, None, None, None);
    while let [flag, arg, tail @ ..] = rest {
        match flag.as_str() {
            "--from" if from.is_none() => from = Some(Path::new(arg)),
            "--resume" if resume.is_none() => resume = Some(Path::new(arg)),
            "--select" if select.is_none() && route.is_none() && connection.is_none() => {
                select = Some(arg.as_str())
            }
            "--stop" if stop.is_none() && route.is_some() => stop = Some(arg.parse()?),
            "--scene" | "--view" if scene.is_none() => {
                let (input, next) = crate::scene::cook::Input::parse(flag, arg, tail)?;
                scene = Some(input);
                rest = next;
                continue;
            }
            _ if connection.is_some() => break,
            _ => bail!("Unexpected road option {flag}"),
        }
        rest = tail;
    }
    ensure!(
        rest.is_empty() || connection.is_some(),
        "Incomplete road option"
    );
    let (book, scene, game_info) = if bundled {
        ensure!(scene.is_none(), "A .tvg file supplies its own scene");
        let g = game::open(
            Path::new(project),
            digest.context("Expected a game identity")?,
        )?;
        (g.book, g.scene, Some(g.info))
    } else {
        let scene = match scene {
            Some(input) => input.read()?.0,
            None => Scene::read(&game::setting(None)?)?,
        };
        ensure!(scene.expedition, "Expected an expedition scene");
        let book = match digest {
            Some(id) => files::product(Path::new(project), id, &scene.landmarks)?,
            None => files::load(Path::new(project), &scene.landmarks)?,
        };
        (book, scene, None)
    };
    let mut road = files::open(&book, from, resume)?;
    if let Some(id) = select {
        road.select(id)?;
    }
    let Some(output) = output else {
        let mut info = road.report();
        if let Some(section) = game_info {
            info["game"] = section
        }
        return Ok(info);
    };
    if let Some((chapter, connection)) = connection {
        return connection.run(road, chapter, scene, output, rest);
    }
    let tour = route.map(|legs| Tour::read(legs, stop)).transpose()?;
    if op == "practice" {
        return practice(road, tour.as_ref().unwrap(), scene.seat, output);
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        interactive(&book, scene, road, output, tour, op == "preview")
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    bail!("Road preview, play and tour require Windows x64 with D3D12")
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn interactive(
    book: &Book,
    scene: Scene,
    road: Road<'_>,
    output: &Path,
    tour: Option<Tour<'_>>,
    preview: bool,
) -> Result<Value> {
    let journal = taktvale_action::frontier::Journal::new(book.templates()[0].clone())
        .map_err(anyhow::Error::msg)?;
    let game = crate::Session::new(
        Take::from_recording(Recording::Local(journal.save()), true)?,
        scene,
        crate::Weather::read("breeze")?,
    )?;
    if preview {
        return crate::display::window::road::preview(&game, road, output);
    }
    crate::display::window::road::play(game, road, output, tour)
}
