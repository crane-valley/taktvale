use super::{
    super::link::{Drive, Message, Role},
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
use taktvale_expedition::frontier::crew::{Host, Placement, Turn};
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
    tx.send(Message::Sync(0, [0; 32]))?;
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

fn follow(placement: Option<Placement>) -> Result<()> {
    let mut m = mission(&[])?;
    m.ticks = 1021;
    let look = sample(0)?.desk.look;
    let mut before = Trip::new(&m, 3, look)?;
    before.seek(910)?;
    let start = Recording::capture(before.journal, placement)?;
    let mut host = Host::bind(start.restore()?, 0, 2, true)?;
    let port = host.port()?;
    let fresh = Recording::capture(Journal::new(m.clone()).map_err(told)?, placement)?;
    let mut guest = Trip::new(&m, 1, look)?;
    guest.pilot = Pilot::Guide;
    let role = Role::Join {
        port,
        slot: 1,
        buffered: false,
    };
    guest.link = Some(Link::open(role, fresh.restore()?, true));
    host.wait(Duration::from_secs(6))?;
    assert_eq!(host.traffic().catchup, 910);
    while !host.log().done() {
        let button = if host.log().boundary() == 920 {
            Button::Dodge
        } else {
            Button::Wait
        };
        host.advance(Some(Input {
            x: 0,
            z: -1,
            button,
        }))?;
    }
    let since = Instant::now();
    while guest.link.as_ref().unwrap().finished.is_none() {
        guest.update(Duration::ZERO)?;
        assert_eq!(guest.link.as_ref().unwrap().failure, None);
        assert!(since.elapsed() < Duration::from_secs(6));
        thread::yield_now();
    }
    let link = guest.link.as_ref().unwrap();
    assert!(link.joined && guest.fighting());
    assert_eq!(link.finished.unwrap().receipts, 1);
    assert_eq!(guest.journal.save(), host.log().save());
    let name = format!("taktvale-emberford-{}-{port}.json", std::process::id());
    let file = std::env::temp_dir().join(name);
    guest.store(&file)?;
    let bytes = std::fs::read(&file)?;
    std::fs::remove_file(&file)?;
    assert_eq!(bytes, serde_json::to_vec(&host.log().recording()?)?);
    assert_eq!(Recording::read(&bytes)?.restore()?.placement(), placement);
    let dodge = guest.journal.save().at(920).unwrap()[0].button;
    assert_eq!(dodge, Button::Dodge);
    Ok(())
}
