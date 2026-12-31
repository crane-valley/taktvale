use super::{
    super::link::{Drive, Message, Party},
    *,
};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    thread,
    time::Instant,
};
use taktvale_expedition::host::{Guest, Host, Placement, Timeline, Turn, Voyage};
use taktvale_space::{Position, WorldAnchor, WorldTick};

fn linked(slot: usize, joined: bool) -> Result<(Trip, Sender<Message>, Arc<Mutex<Drive>>)> {
    let mut trip = sample(slot)?;
    let (tx, messages) = mpsc::channel();
    let input = Arc::new(Mutex::new(Drive::default()));
    trip.pilot = Pilot::Local;
    trip.link = Some(Link {
        input: input.clone(),
        messages,
        writer: None,
        placement: None,
        hosting: false,
        players: 0,
        joined,
        finished: None,
        failure: None,
    });
    Ok((trip, tx, input))
}

#[test]
fn taps_survive_redraws_and_clear_when_the_window_loses_focus() -> Result<()> {
    let (mut trip, _tx, input) = linked(1, true)?;
    let take = || input.lock().unwrap().take();
    trip.button(Key::P)?;
    assert!(!trip.desk.paused);
    trip.desk.controls.keys.set(Key::W, true);
    trip.button(Key::E)?;
    trip.receive()?;
    trip.receive()?;
    let ahead = |button| Some(Input { x: 1, z: 0, button });
    assert_eq!(take(), ahead(Button::Use));
    assert_eq!(take(), ahead(Button::Wait));
    trip.primary();
    trip.receive()?;
    trip.blur();
    assert_eq!(take(), Some(Input::default()));
    trip.button(Key::G)?;
    assert_eq!(take(), None);
    trip.button(Key::G)?;
    assert_eq!(take(), Some(Input::default()));
    Ok(())
}

#[test]
fn a_different_expedition_stops_before_any_further_turn() -> Result<()> {
    let (mut trip, tx, _) = linked(0, false)?;
    tx.send(Message::Sync(0, "0".repeat(64)))?;
    let turn = Turn {
        commands: trip.game().scripted(),
        players: 3,
    };
    tx.send(Message::Turn(0, turn))?;
    assert!(trip.receive().is_err());
    assert_eq!(trip.at(), 0);
    Ok(())
}

#[test]
fn a_late_guest_shows_only_committed_turns() -> Result<()> {
    follow(None)
}

#[test]
fn a_placed_guest_records_the_clock_and_anchor_of_the_host() -> Result<()> {
    let at = Position::new([4096000000, -1, -4096000000]).unwrap();
    follow(Some(Placement {
        anchor: WorldAnchor::new(at),
        first_tick: WorldTick((1_u64 << 53) - 1),
    }))
}

fn wait(what: &str, mut done: impl FnMut() -> Result<bool>) -> Result<()> {
    let since = Instant::now();
    while !done()? {
        ensure!(
            since.elapsed() < Duration::from_secs(20),
            "Waited for {what}"
        );
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

fn window(party: Party, slot: usize) -> Result<Trip> {
    let look = sample(0)?.desk.look;
    let mut trip = Trip::new(party.log().game().mission(), slot, look)?;
    trip.pilot = Pilot::Guide;
    trip.link = Some(Link::open(party, true));
    Ok(trip)
}

fn follow(placement: Option<Placement>) -> Result<()> {
    let mut m = mission(&[])?;
    m.ticks = 1021;
    let look = sample(0)?.desk.look;
    let mut before = Trip::new(&m, 3, look)?;
    before.seek(910)?;
    let start = Recording::capture(before.journal, placement)?;
    let mut host = Host::listen(start.restore()?, 0, 2, true)?;
    let port = host.port()?;
    let joining = thread::spawn(move || Guest::join(port, 1, false, &mut None, || false));
    assert!(host.gather(|| false)?);
    assert_eq!(host.traffic().session.catchup, 910);
    let playing = thread::spawn(move || -> Result<_> {
        while !host.log().done() {
            let button = if host.log().boundary() == 920 {
                Button::Dodge
            } else {
                Button::Wait
            };
            let input = Input {
                x: 0,
                z: -1,
                button,
            };
            host.turn(Some(input), || false)?;
        }
        Ok(host.finish()?.0)
    });
    let mut guest = window(Party::Guest(joining.join().unwrap()?), 1)?;
    wait("the end", || {
        guest.update(Duration::ZERO)?;
        let link = guest.link.as_ref().unwrap();
        assert_eq!(link.failure, None);
        Ok(link.finished.is_some())
    })?;
    let log = playing.join().unwrap()?;
    let link = guest.link.as_ref().unwrap();
    assert!(link.joined && guest.fighting());
    assert!(link.finished.unwrap().session.receipts > 0);
    let name = format!("taktvale-emberford-{}-{port}.json", std::process::id());
    let file = std::env::temp_dir().join(name);
    guest.store(&file)?;
    let bytes = std::fs::read(&file)?;
    std::fs::remove_file(&file)?;
    assert_eq!(bytes, serde_json::to_vec(&log.recording()?)?);
    let copy = Recording::read(&bytes)?.restore()?;
    assert_eq!(copy.world().placement(), placement);
    let dodge = guest.journal.save().at(920).unwrap()[0].button;
    assert_eq!(dodge, Button::Dodge);
    Ok(())
}

#[test]
fn a_host_that_leaves_ends_the_party_for_its_guest() -> Result<()> {
    let log = Timeline::begin(mission(&[])?, None)?;
    let host = Host::listen(log, 0, 2, true)?;
    let port = host.port()?;
    let mut host = window(Party::Host(host), 0)?;
    let guest = Guest::join(port, 1, true, &mut None, || false)?;
    let mut guest = window(Party::Guest(guest), 1)?;
    wait("a second of play", || {
        host.update(Duration::ZERO)?;
        guest.update(Duration::ZERO)?;
        Ok(guest.at() > 60)
    })?;
    host.hang_up()?;
    let traffic = host.link.as_ref().unwrap().finished.unwrap();
    assert_eq!((traffic.session.receipts, traffic.session.lost), (1, 0));
    wait("the end", || {
        guest.update(Duration::ZERO)?;
        let link = guest.link.as_ref().unwrap();
        assert_eq!(link.failure, None);
        Ok(link.finished.is_some())
    })?;
    assert!(!guest.done());
    assert_eq!(guest.journal.save(), host.journal.save());
    Ok(())
}
