//! An independent local voyage. The frozen quay serializes its players.
//! Only a complete, replayed route publishes a playable village.
pub(super) mod boarding;

use super::{
    Adventure, Book, files,
    journeys::{local, restore},
};
use crate::road::{Road, Tour, party::Connection, practice};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use taktvale_action::camp::store::Store;

fn stage(parent: &Path) -> Result<PathBuf> {
    // A crash can leave staging data. Never reuse or erase it.
    for i in 0..64 {
        let dir = parent.join(format!(".voyage-{}-{i}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Archive the abandoned voyage folders")
}

fn check(folder: &Path, file: &str, expected: &[u8]) -> Result<()> {
    let path = folder.join(file);
    ensure!(
        local(&path)?.is_some_and(|m| m.is_file())
            && files::read(&path, expected.len())? == expected,
        "Cannot verify {file}"
    );
    Ok(())
}

fn publish(from: &Path, to: &Path) -> Result<()> {
    ensure!(local(to)?.is_none(), "Choose an unused destination");
    fs::rename(from, to)?;
    #[cfg(unix)]
    fs::File::open(
        to.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?
    .sync_all()?;
    Ok(())
}

fn manifest(save: &Path, id: &[u8]) -> Result<()> {
    ensure!(
        local(save)?.is_some_and(|m| m.is_dir()),
        "Expected a voyage folder"
    );
    check(save, "campaign.id", id)?;
    ensure!(
        local(&save.join("Trips"))?.is_some_and(|m| m.is_dir()),
        "Missing journeys"
    );
    Ok(())
}

fn start(book: &Book, seed: &Path, save: &Path) -> Result<Store> {
    let contract = book
        .definition()
        .outpost
        .as_ref()
        .context("Provision the game before sailing")?;
    let id = book.id().as_bytes();
    if local(save)?.is_none() {
        let parent = save.parent().context("Expected a new voyage folder")?;
        let dir = stage(parent)?;
        let quay = Store::import(seed, &dir.join("Quay"))?;
        ensure!(
            quay.tip() == contract.tip,
            "Different settlement at departure"
        );
        drop(quay);
        fs::create_dir(dir.join("Trips"))?;
        files::write(&dir, "campaign.id", id)?;
        publish(&dir, save)?;
    }
    manifest(save, id)?;
    let quay = Store::open(&save.join("Quay")).context("Open one voyage at a time")?;
    ensure!(
        quay.tip() == contract.tip,
        "The departure village has changed"
    );
    Ok(quay)
}

fn arrive(book: &Book, quay: &Store, road: &Road<'_>, save: &Path) -> Result<Value> {
    let home = save.join("Home");
    let meta = local(&home)?;
    if road.choice().is_some() {
        ensure!(meta.is_none(), "Missing the final journey");
        return Ok(Value::Null);
    }
    let receipt = quay
        .delivery(book, &road.progress.encode())
        .map_err(anyhow::Error::msg)?;
    let expected = receipt.report().clone();
    let bytes = serde_json::to_vec_pretty(&expected)?;
    if let Some(meta) = &meta {
        ensure!(meta.is_dir(), "Expected a returned village");
        check(&home, "cargo.json", &bytes)?;
    } else {
        let landing = stage(save)?;
        let seed = landing.join("departure.tvc");
        quay.export(&seed)?;
        let mut village = Store::import(&seed, &landing.join("Village"))?;
        village.deliver(receipt)?;
        ensure!(
            expected["next_tip"] == village.tip(),
            "Unexpected village tip"
        );
        drop(village);
        files::write(&landing, "cargo.json", &bytes)?;
        publish(&landing, &home)?;
    }
    let village = Store::open(&home.join("Village"))?;
    Ok(
        json!({"path":home.join("Village"),"receipt":expected,"tip":village.tip(),
         "published":meta.is_none()}),
    )
}

fn drive(
    book: &Book,
    scene: super::Scene,
    road: Road<'_>,
    out: &Path,
    practice_only: bool,
    tour: Option<Tour<'_>>,
) -> Result<Value> {
    if practice_only {
        return practice(
            road,
            tour.as_ref().context("Expected a guide")?,
            scene.seat,
            out,
        );
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        crate::road::interactive(book, scene, road, out, tour, false)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = book;
        bail!("Use --guide for play without Windows x64 and D3D12")
    }
}

pub(in crate::road) fn run(file: &Path, args: &[String]) -> Result<Value> {
    if file == Path::new("--port") {
        let [port, save, tail @ ..] = args else {
            bail!(
                "Use road passage --port FOLDER SAVE [--host CHAPTER SEATS|--join SLOT|--drill CHAPTER|--status|--guide|--tour ROUTE [--stop BOUNDARY]]"
            )
        };
        let dir = Path::new(port);
        let id = String::from_utf8(files::read(&dir.join("game.id"), 64)?)?;
        return play(
            &dir.join("game.tvg"),
            &id,
            &dir.join("village.tvc"),
            save,
            tail,
        );
    }
    const USAGE: &str = "Use road passage GAME ID SEED.tvc SAVE [--host CHAPTER SEATS|--join SLOT|--drill CHAPTER|--status|--guide|--tour ROUTE [--stop BOUNDARY]]";
    let [id, seed, dst, options @ ..] = args else {
        bail!(USAGE)
    };
    ensure!(
        super::is_game(file)
            && ![seed, dst]
                .iter()
                .any(|s| s.is_empty() || s.starts_with("--")),
        USAGE
    );
    play(file, id, Path::new(seed), dst, options)
}

// A launcher may name the whole route every time. Play exactly one leg,
// and only advance past chapters actually delivered along that route.
fn next_leg<'a>(route: &'a str, book: &Book, road: &Road<'_>) -> Result<&'a str> {
    if !route.contains(',') {
        return Ok(route);
    }
    let tour = Tour::read(route, None)?;
    let legs = &tour.legs;
    let chapters = &book.definition().chapters;
    let mut current = &chapters[0];
    ensure!(
        current.id == legs[0],
        "Start the route at the first chapter"
    );
    for id in &legs[1..] {
        ensure!(
            current.next.iter().any(|s| s == *id),
            "Unreachable leg in crew route"
        );
        current = chapters
            .iter()
            .find(|c| c.id == *id)
            .context("Unknown chapter")?;
    }
    let delivered = road.status["deliveries"]
        .as_array()
        .context("Missing campaign receipts")?;
    ensure!(
        delivered.len() < legs.len()
            && delivered
                .iter()
                .zip(legs)
                .all(|(d, id)| d["chapter"].as_str() == Some(*id)),
        "Choose a route that continues the delivered chapters"
    );
    Ok(legs[delivered.len()])
}

enum Mode<'a> {
    Solo(bool, Option<Tour<'a>>),
    Host {
        chapter: &'a str,
        seats: &'a str,
        options: &'a [String],
    },
    Drill {
        chapter: &'a str,
        options: &'a [String],
    },
}

fn play(file: &Path, id: &str, seed: &Path, dst: &str, options: &[String]) -> Result<Value> {
    ensure!(
        !dst.is_empty() && !dst.starts_with("--"),
        "Expected a save folder"
    );
    let Adventure { book, scene, info } = super::open(file, id)?;
    let save = Path::new(dst);
    let mode = match options {
        [flag] if flag == "--status" => {
            return boarding::visit(&book, scene, info, save, None);
        }
        [flag, seat, rest @ ..] if flag == "--join" => {
            return boarding::visit(&book, scene, info, save, Some((seat, rest)));
        }
        [flag, chapter, seats, rest @ ..] if flag == "--host" => {
            ensure!(
                matches!(seats.as_str(), "2" | "3" | "4"),
                "Host two to four seats"
            );
            Mode::Host {
                chapter,
                seats,
                options: rest,
            }
        }
        [flag, chapter, rest @ ..] if flag == "--drill" => Mode::Drill {
            chapter,
            options: rest,
        },
        [] => Mode::Solo(false, None),
        [flag, route, rest @ ..] if flag == "--guide" || flag == "--tour" => {
            let stop = match rest {
                [] => None,
                [key, n] if key == "--stop" => Some(n.parse()?),
                _ => bail!("Expected an optional --stop BOUNDARY"),
            };
            Mode::Solo(flag == "--guide", Some(Tour::read(route, stop)?))
        }
        _ => bail!(
            "Use --status, --host CHAPTER SEATS, --join SLOT, --drill CHAPTER or --guide|--tour ROUTE"
        ),
    };
    let quay = start(&book, seed, save)?;
    let (mut road, next) = restore(&save.join("Trips"), &book)?;
    let mut report = road.report();
    if road.choice().is_some() {
        ensure!(
            local(&save.join("Home"))?.is_none(),
            "Missing the final journey"
        );
        let out = next.context("Archive this set of journeys")?;
        report = match mode {
            Mode::Solo(headless, tour) => drive(&book, scene, road, &out, headless, tour)?,
            Mode::Host {
                chapter,
                seats,
                options,
            } => {
                let chapter = next_leg(chapter, &book, &road)?;
                let listen = boarding::announce(id, &out, &road, chapter, seats.parse()?)?;
                Connection::Socket {
                    op: "host",
                    port: "0",
                    number: seats,
                    listen: Some(listen),
                }
                .run(road, chapter, scene, &out, options)?
            }
            Mode::Drill { chapter, options } => {
                let chapter = next_leg(chapter, &book, &road)?;
                Connection::Drill.run(road, chapter, scene, &out, options)?
            }
        };
        report["journey"] = json!(out);
        road = files::open(&book, None, Some(&out))?;
    }
    report["home"] = arrive(&book, &quay, &road, save)?;
    report["game"] = info;
    Ok(report)
}
