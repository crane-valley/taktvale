//! Use the same confirmed party history on both sides of the camp door.
use super::*;
use crate::party::{Cancel, Drill, Job};
use taktvale_action::frontier::world::MAX_WORLD_SAVE;

pub(super) enum Connection<'a> {
    Socket {
        op: &'a str,
        port: &'a str,
        number: &'a str,
        listen: Option<crate::party::Listen>,
    },
    Drill,
}

impl Connection<'_> {
    pub fn run(
        self,
        mut road: Road<'_>,
        chapter: &str,
        scene: Scene,
        out: &Path,
        options: &[String],
    ) -> Result<Value> {
        road.select(chapter)?;
        let take = road.ticket()?;
        let path = out.join("party.json");
        let create = || std::fs::create_dir(out).context("Choose a new journey folder");
        let (take, result) = match self {
            Self::Drill => {
                let group = Drill::parse(&take, options)?;
                create()?;
                (take, group.run(out)?)
            }
            Self::Socket {
                op,
                port,
                number,
                listen,
            } => {
                let mut args = vec![
                    port.to_owned(),
                    number.to_owned(),
                    path.to_str()
                        .context("Expected a UTF-8 output path")?
                        .to_owned(),
                ];
                args.extend_from_slice(options);
                let mut job = Job::parse(&take, op, &args)?;
                job.listen = listen;
                #[cfg(not(all(windows, target_arch = "x86_64")))]
                ensure!(
                    job.headless(),
                    "Use --guide or --orders for a headless party"
                );
                create()?;
                if job.headless() {
                    (take, job.run(&Cancel::default(), &mut ())?)
                } else {
                    play(take, scene, job)?
                }
            }
        };
        let data = files::read(&path, MAX_WORLD_SAVE)?;
        let outcome = verified(&take, &data, &result)?;
        road.accept(out, &take, &result, &data, outcome)?;
        files::write(out, "party-report.json", &serde_json::to_vec(&result)?)?;
        let mut summary = road.close(out)?;
        summary["party"] = result;
        summary["ok"] = json!(!road.failed);
        Ok(summary)
    }
}

// A result file can outlive its socket. Require the exact session output
// and the complete original prefix before touching any campaign progress.
fn verified(take: &Take, bytes: &[u8], result: &Value) -> Result<Option<Stage>> {
    ensure!(
        result["save_sha256"] == digest(bytes),
        "Different party result"
    );
    let save = WorldSave::read(bytes).map_err(anyhow::Error::msg)?;
    let log = save.verify().map_err(anyhow::Error::msg)?;
    let placement = take.placement.context("Expected a placed expedition")?;
    let local = save.expedition();
    let start = take.local();
    ensure!(
        log.first_tick() == placement.first_tick
            && log.anchor() == placement.anchor
            && local.mission == start.mission
            && local
                .lanes
                .iter()
                .zip(&start.lanes)
                .all(|(a, b)| a.starts_with(b)),
        "Different campaign departure"
    );
    let game = log.game();
    Ok(game.finished().then_some(game.state().stage))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn play(take: Take, mut scene: Scene, job: Job) -> Result<(Take, Value)> {
    scene.seat = job.seat();
    let session = crate::Session::new(take, scene, crate::Weather::read("breeze")?)?;
    let result = crate::display::window::party(&session, job)?;
    Ok((session.take, result))
}
#[cfg(not(all(windows, target_arch = "x86_64")))]
fn play(_: Take, _: Scene, _: Job) -> Result<(Take, Value)> {
    bail!("A window requires Windows x64 and D3D12")
}

#[cfg(test)]
#[test]
fn even_a_replayable_result_must_continue_this_seats_own_departure() -> Result<()> {
    use taktvale_action::{
        frontier::{
            campaign::{Manifest, sample},
            world::WorldJournal,
        },
        space3::{Position, WorldAnchor, WorldTick},
    };

    let book = Manifest::read(sample::MANIFEST)
        .unwrap()
        .bind(sample::templates().unwrap())
        .unwrap();
    let ledger = Progress::new(&book);
    let mut log = ledger.start("spark").unwrap();
    let empty = log.save().unwrap();
    log.step(log.game().scripted()).unwrap();
    let prefix = log.save().unwrap();
    let take = Take::from_recording(Recording::Placed(prefix.clone()), true)?;
    let check = |save: &WorldSave| -> Result<Option<Stage>> {
        let data = serde_json::to_vec(save)?;
        verified(&take, &data, &json!({"save_sha256":digest(&data)}))
    };
    assert_eq!(check(&prefix)?, None);
    assert!(check(&empty).is_err());
    log.step(log.game().scripted()).unwrap();
    let continued = log.save().unwrap();
    assert_eq!(check(&continued)?, None);
    let mut other = ledger.start("spark").unwrap();
    let mut different = other.game().scripted();
    different[3].z = if different[3].z == 0 { 1 } else { 0 };
    other.step(different).unwrap();
    other.step(other.game().scripted()).unwrap();
    assert!(check(&other.save().unwrap()).is_err());
    for (at, time) in [
        (log.anchor(), WorldTick(log.first_tick().0 + 1)),
        (
            WorldAnchor::new(Position::new([0; 3]).unwrap()),
            log.first_tick(),
        ),
    ] {
        let shifted = WorldJournal::new(continued.expedition().verify().unwrap(), at, time)
            .unwrap()
            .save()
            .unwrap();
        assert!(check(&shifted).is_err());
    }
    let stale = json!({"save_sha256":digest(&serde_json::to_vec(&prefix)?)});
    assert!(verified(&take, &serde_json::to_vec(&continued)?, &stale).is_err());
    Ok(())
}
