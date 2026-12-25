//! Play a photography assignment one delivered view at a time. This
//! controller is shared by the command line and the native viewfinder.
use crate::{
    Brief,
    camera::{self, Cue, Script, brief::Fit},
    create, digest,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};
use taktvale_observer::wilds::{
    feed::{Actor, View},
    network::record::Recording,
};

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub mod hud;
mod task;
#[cfg(test)]
mod tests;

pub const LIMIT: usize = 2048;
const HISTORY_BYTES: usize = 128 * 1024;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    First,
    Last,
    Next,
    Previous,
    Change,
    Seek(u32),
    Subject(u64),
    Track,
    Cycle,
    Back,
    OrbitLeft,
    OrbitRight,
    Higher,
    Lower,
    Wider,
    Closer,
    Reset,
    Shutter,
    Undo,
    Restart,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    history_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    brief_sha256: Option<String>,
    steps: Vec<Action>,
}
impl Input {
    fn read(path: &str) -> Result<Self> {
        let data = crate::bytes(path, HISTORY_BYTES)?;
        ensure!(
            data.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
            "Expected a versioned action list"
        );
        let log: Self = serde_json::from_slice(&data)?;
        ensure!(
            log.version == 1 && log.steps.len() <= LIMIT,
            "Expected version 1 with up to {LIMIT} actions"
        );
        Ok(log)
    }
}
pub struct Trip<'a> {
    pub film: &'a Recording,
    brief: Brief,
    brief_data: Vec<u8>,
    index: usize,
    pub camera: Script,
    taken: Vec<Cue>,
    steps: Vec<Action>,
    attempts: Vec<Value>,
    notice: &'static str,
}

impl<'a> Trip<'a> {
    pub fn start(film: &'a Recording, path: &str) -> Result<Self> {
        let brief_data = crate::bytes(path, 4096)?;
        Self::new(film, brief_data)
    }
    fn new(film: &'a Recording, brief_data: Vec<u8>) -> Result<Self> {
        let brief = Brief::read(&brief_data)?;
        let first = task::initial(film, &brief)?;
        Ok(Self {
            film,
            brief,
            brief_data,
            index: 0,
            camera: first,
            taken: vec![],
            steps: vec![],
            attempts: vec![],
            notice: "",
        })
    }
    pub fn load(&self, path: &str) -> Result<Vec<Action>> {
        let log = Input::read(path)?;
        if let Some(history) = log.history_sha256 {
            ensure!(
                self.film.summary()["history_sha256"] == history,
                "Different view history"
            )
        }
        if let Some(id) = log.brief_sha256 {
            ensure!(digest(&self.brief_data) == id, "Different field assignment")
        }
        Ok(log.steps)
    }
    pub fn replay(&mut self, steps: &[Action]) -> Result<()> {
        for &action in steps {
            self.act(action)
                .with_context(|| format!("At /steps/{}", self.steps.len()))?;
        }
        Ok(())
    }
    fn view(&self) -> &View {
        &self.film.views()[self.index]
    }
    fn cue(&self) -> Cue {
        self.camera.cues[0]
    }
    fn actor(&self) -> Result<Actor> {
        camera::actor(self.view(), self.cue().subject)
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn kept(&self) -> usize {
        self.taken.len()
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn at_limit(&self) -> bool {
        self.steps.len() == LIMIT
    }
    pub fn complete(&self) -> bool {
        self.taken.len() == self.brief.shots.len()
    }
    fn fit(&self) -> Result<Fit> {
        let cue = self.cue();
        self.brief
            .verdict(self.film, &self.taken, &cue, cue.centered(self.film)?)
    }
    pub fn act(&mut self, action: Action) -> Result<()> {
        ensure!(self.steps.len() < LIMIT, "Action limit reached");
        let last = self.notice;
        self.notice = "";
        if let Err(e) = self.perform(action) {
            self.notice = last;
            return Err(e);
        }
        self.steps.push(action);
        Ok(())
    }
    fn perform(&mut self, action: Action) -> Result<()> {
        use Action::*;
        match action {
            Shutter => {
                let fit = self.fit()?;
                let cue = self.cue();
                let row = json!({"step":self.steps.len(),"tick":cue.tick,"subject":cue.subject,"shot":self.taken.len()+1,"verdict":fit});
                self.attempts.push(row);
                if fit == Fit::Ready {
                    self.taken.push(cue);
                    self.notice = "SHOT KEPT";
                } else {
                    self.notice = "MISSED";
                }
            }
            Undo => {
                if let Some(prev) = self.taken.pop() {
                    self.index = self.index_of(prev.tick)?;
                    self.camera.cues[0] = prev;
                    self.notice = "SHOT REMOVED";
                } else {
                    self.notice = "NO SHOTS"
                }
            }
            Restart => {
                self.camera = task::initial(self.film, &self.brief)?;
                self.index = 0;
                self.taken.clear();
                self.notice = "RESTARTED";
            }
            First => self.jump(0)?,
            Last => self.jump(self.film.views().len() - 1)?,
            Previous => self.jump(self.index.saturating_sub(1))?,
            Next => self.jump((self.index + 1).min(self.film.views().len() - 1))?,
            Change => self.next_motion()?,
            Seek(t) => self.jump(self.index_of(t)?)?,
            Cycle | Back => self.cycle(action == Back)?,
            Subject(id) => self.look(id)?,
            Track => self.track()?,
            Reset => self.look(self.cue().subject)?,
            OrbitLeft | OrbitRight | Higher | Lower | Wider | Closer => self.adjust(action),
        }
        Ok(())
    }
    pub fn selections(&self) -> Option<Script> {
        if self.taken.is_empty() {
            return None;
        }
        let mut result = self.camera.clone();
        result.cues.clone_from(&self.taken);
        Some(result)
    }
    pub fn report(&self) -> Result<Value> {
        Ok(
            json!({"ok":true,"record":self.film.summary(),"step_count":self.steps.len(),
            "attempts":self.attempts,"complete":self.complete(),"accepted":self.taken.len(),
            "required":self.brief.shots.len(),"current":self.cue(),"actor":camera::position(self.actor()?),
            "verdict":self.fit()?,"notice":self.notice,"camera":self.selections()}),
        )
    }
    pub fn save(&self, root: &Path, record: &[u8]) -> Result<()> {
        fs::create_dir(root).context("Choose a new field journal directory")?;
        create(&root.join("route.rwv"), record)?;
        create(&root.join("brief.json"), &self.brief_data)?;
        let input = Input {
            version: 1,
            history_sha256: Some(
                self.film.summary()["history_sha256"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            ),
            brief_sha256: Some(digest(&self.brief_data)),
            steps: self.steps.clone(),
        };
        let steps = serde_json::to_vec(&input)?;
        ensure!(steps.len() <= HISTORY_BYTES, "Input log overflow");
        create(&root.join("inputs.json"), &steps)?;
        if let Some(camera) = self.selections() {
            create(
                &root.join("camera.json"),
                &serde_json::to_vec_pretty(&camera)?,
            )?;
        }
        create(
            &root.join("session.json"),
            &serde_json::to_vec_pretty(&self.report()?)?,
        )
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn print(&self, data: &[u8], path: &Path, debug: bool) -> Result<Value> {
        ensure!(self.complete(), "Finish the assignment to print the album");
        crate::photograph(
            self.film,
            data,
            &self.selections().unwrap(),
            path,
            debug,
            Some((&self.brief, &self.brief_data)),
        )
    }
}
