use super::*;
use crate::project::{
    Attempt, Failure, Position, Prepared, Report, Request, Selection, Target, WriteStage,
};
use serde_json::json;

fn selection(log: &Log) -> io::Result<Selection> {
    Ok(Selection {
        selected: position(log)?,
        pending_repairs: vec![],
    })
}

fn position(log: &Log) -> io::Result<Position> {
    let recording = log.recording()?;
    let tip = Sha256::digest(serde_json::to_vec(&recording)?);
    let placement = log.world().map(|world| {
        let origin = world.anchor().origin();
        json!({
            "anchor":{"region":origin.region(),"local":origin.local()},
            "first_tick":world.first_tick().0.to_string(),
            "world_tick":world.world_tick().0.to_string()
        })
    });
    let game = log.game();
    Ok(Position {
        boundary: log.boundary().into(),
        phase: "input_boundary",
        ordinal: log.boundary().into(),
        tip: format!("{tip:x}"),
        state: game.digest(),
        trace: Some(game.trace()),
        native: json!({
            "kind":"tick", "mission":game.mission().digest(), "rules":game.mission().rules,
            "placement":placement, "stage":game.state().stage, "connection_mask":"not_stored",
            "wildlife_tick":game.wildlife().tick(), "combat_tick":game.hunt().state().tick
        }),
    })
}

impl Target for Recording {
    fn project(&self, request: Request<'_>) -> Result<Report, Failure> {
        let next = self
            .restore()
            .map_err(|_| Failure::Source("invalid_recording"))?;
        request.run("emberford", |reader| {
            let (log, tape) = Log::read_tape(reader)?;
            let problem = if log.placement() != next.placement() {
                Some("placement_mismatch")
            } else if log.id != next.id {
                Some("mission_mismatch")
            } else if log.prefix(log.boundary()) != next.prefix(log.boundary()) {
                Some("command_mismatch")
            } else {
                None
            };
            Ok(Prepared {
                current: selection(&log)?,
                target: position(&next)?,
                problem,
                effects: json!({"turns":next.boundary().saturating_sub(log.boundary()),"base_boundary":tape.first}),
                publish: move |files, attempt: &mut Attempt| {
                    let mut writer = log.attach(files, tape);
                    writer.extend_with(next)?;
                    attempt.completed_through = writer.boundary().into();
                    attempt.completed_ordinal = attempt.completed_through;
                    attempt.stage = WriteStage::Readback;
                    #[cfg(test)]
                    publication::faults::point("project", "readback")?;
                    let locked = writer.disk.as_ref().unwrap().files.reader();
                    selection(&Log::read_tape(locked)?.0)
                },
            })
        })
    }
}
