//! The file host and the read-only authoring tools admit the same departures.
use super::*;

pub struct Leg {
    pub chapter: String,
    pub start: WorldSave,
    pub save: WorldSave,
}

pub struct Rehearsal<'a> {
    pub progress: Progress<'a>,
    pub legs: Vec<Leg>,
    pub report: Value,
}

impl<'a> Progress<'a> {
    /// Consume this view of the ledger. A rejected route never publishes a prefix.
    pub fn rehearse(mut self, route: &str) -> Result<Rehearsal<'a>> {
        let path: Vec<_> = route.split(',').take(MAX_CHAPTERS + 1).collect();
        if path.len() > MAX_CHAPTERS || path.iter().any(|id| id.is_empty()) {
            return Err("expected_route");
        }
        let mut legs = Vec::with_capacity(path.len());
        let mut failure = None;
        for id in path {
            let mut world = self.start(id)?;
            let start = world.save()?;
            while !world.game().finished() {
                world.step(world.game().scripted())?;
            }
            let save = world.save()?;
            let won = world.game().state().stage == Stage::Won;
            if won {
                self.claim(id, save.clone())?;
            } else {
                failure = Some(json!({"chapter":id,"outcome":world.game().report()}));
            }
            legs.push(Leg {
                chapter: id.to_owned(),
                start,
                save,
            });
            if !won {
                break;
            }
        }
        let mut report = self.status();
        if let Some(failed) = failure {
            report["ok"] = json!(false);
            report["failed"] = failed;
        }
        Ok(Rehearsal {
            progress: self,
            legs,
            report,
        })
    }
}
