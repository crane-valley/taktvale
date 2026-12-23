//! Discover a player host from the current voyage on this machine.
//! A guest only writes into a new seat folder. Only the host closes the trip.
use super::super::{Scene, journeys};
use super::*;
use crate::{digest, party::Listen};
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lobby {
    version: u8,
    game: String,
    head: String,
    active: Option<String>,
    chapter: String,
    seats: u8,
    port: u16,
    until: Option<u32>,
}

fn held(road: &Road<'_>) -> Result<Option<String>> {
    road.held
        .as_ref()
        .map(|s| Ok(digest(&serde_json::to_vec(s)?)))
        .transpose()
}

pub(in crate::road::game) fn announce(
    game: &str,
    trip: &Path,
    road: &Road<'_>,
    chapter: &str,
    seats: u8,
) -> Result<Listen> {
    let mut lobby = Lobby {
        version: 1,
        game: game.to_owned(),
        head: road.status["head"]
            .as_str()
            .context("Missing campaign head")?
            .to_owned(),
        active: held(road)?,
        chapter: chapter.to_owned(),
        seats,
        port: 0,
        until: None,
    };
    let trip = trip.to_owned();
    Ok(Box::new(move |port, until| {
        let lease = File::create_new(trip.join("lobby.lock"))?;
        lease.try_lock()?;
        lobby.port = port;
        lobby.until = until;
        files::write(&trip, "opening.json", &serde_json::to_vec(&lobby)?)?;
        publish(&trip.join("opening.json"), &trip.join("lobby.json"))?;
        Ok(lease)
    }))
}

fn current(trip: &Path, game: &Value, road: &Road<'_>) -> Result<Option<Lobby>> {
    let path = trip.join("lobby.json");
    let Some(meta) = local(&path)? else {
        return Ok(None);
    };
    ensure!(meta.is_file(), "Invalid voyage lobby");
    let lock = trip.join("lobby.lock");
    ensure!(
        local(&lock)?.is_some_and(|m| m.is_file()),
        "Missing host lease"
    );
    // Ports are reused. An abandoned trip may retain a perfectly valid invitation.
    match File::open(lock)?.try_lock_shared() {
        Ok(()) => return Ok(None),
        Err(TryLockError::WouldBlock) => (),
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    let lobby: Lobby = serde_json::from_slice(&files::read(&path, 2048)?)?;
    ensure!(
        lobby.version == 1
            && (2..=4).contains(&lobby.seats)
            && lobby.port != 0
            && game["file_blake3_256"] == lobby.game
            && road.status["head"] == lobby.head
            && held(road)? == lobby.active,
        "Invitation belongs to a different departure"
    );
    Ok(Some(lobby))
}

fn seat_path(trip: &Path, slot: u8) -> Result<PathBuf> {
    for n in 1..=64 {
        let path = trip.join(format!("Guest-{slot}-{}-{n}", std::process::id()));
        if local(&path)?.is_none() {
            return Ok(path);
        }
    }
    bail!("Archive earlier guest attempts")
}

pub(super) fn visit(
    book: &Book,
    scene: Scene,
    info: Value,
    save: &Path,
    join: Option<(&str, &[String])>,
) -> Result<Value> {
    ensure!(
        book.definition().outpost.is_some(),
        "Provision the game before sailing"
    );
    if join.is_none() && local(save)?.is_none() {
        let mut report = files::open(book, None, None)?.report();
        report["game"] = info;
        report["lobby"] = Value::Null;
        return Ok(report);
    }
    manifest(save, book.id().as_bytes())?;
    let journeys::History { mut road, open, .. } = journeys::scan(&save.join("Trips"), book)?;
    let invite = match open.as_ref() {
        Some(path) if road.choice().is_some() && local(&save.join("Home"))?.is_none() => {
            current(path, &info, &road)?
        }
        _ => None,
    };
    if let Some(lobby) = &invite {
        road.select(&lobby.chapter)?;
    }
    let Some((seat, options)) = join else {
        let mut report = road.report();
        report["game"] = info;
        report["lobby"] = json!(invite);
        return Ok(report);
    };
    let lobby = invite.context("Start the voyage host first")?;
    let slot = seat.parse::<u8>()?;
    ensure!(
        (1..lobby.seats).contains(&slot),
        "Choose an invited guest slot"
    );
    let mut args = options.to_vec();
    if let Some(end) = lobby.until {
        if let [.., flag, n] = options
            && flag == "--until"
        {
            ensure!(
                n.parse::<u32>()? <= end,
                "Guest limit exceeds the host stop"
            );
        } else {
            args.extend(["--until".to_owned(), end.to_string()]);
        }
    }
    let trip = open.context("Missing host trip")?;
    let out = seat_path(&trip, slot)?;
    let mut report = Connection::Socket {
        op: "join",
        port: &lobby.port.to_string(),
        number: seat,
        listen: None,
    }
    .run(road, &lobby.chapter, scene, &out, &args)?;
    report["journey"] = json!(out);
    report["home"] = Value::Null;
    report["game"] = info;
    Ok(report)
}
