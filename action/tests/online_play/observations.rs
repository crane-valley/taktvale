use super::*;
use taktvale_action::online::Observer;
use taktvale_host::replication::{Kind, Subscription, Update};
use taktvale_settlement::observe::Snapshot;

fn provision(game: &str, seats: &str) -> Scratch {
    let root = Scratch::new();
    let mut issued = root.run(&["provision", game, seats, "private", "--observers"]);
    assert_eq!(issued.message("issued")["observers"], true);
    assert!(issued.finish());
    root
}

fn watch(root: &Scratch, room: &Room, seat: u8, budget: usize) -> io::Result<Observer> {
    let path = root.0.join(format!("private/observer-{seat}"));
    let (reader, first) = Observer::connect(&path, &room.endpoint, room.relay.is_some(), budget)?;
    assert_eq!(reader.seat(), seat);
    assert!(matches!(
        first.update,
        Some(Update::Applied {
            sequence: 1,
            baseline: 0,
            ..
        })
    ));
    assert!(first.payload_bytes <= budget);
    assert!(reader.bytes().sent > 20 && reader.bytes().received > first.payload_bytes as u64);
    Ok(reader)
}

fn last(reader: &mut Observer) -> io::Result<()> {
    let until = Instant::now() + Duration::from_secs(10);
    while !reader.poll()?.ended {
        assert!(Instant::now() < until);
    }
    assert!(reader.poll().is_err());
    Ok(())
}

#[test]
fn observation_keys_cannot_play_or_borrow_another_viewpoint() -> io::Result<()> {
    let root = provision("alder", "4");
    let mut room = root.start("host", false, &[]);
    let dir = root.0.join("private/observer-1");
    assert!(
        !root
            .run(&["join", "private/observer-1", room.method, &room.endpoint])
            .finish()
    );
    for role in ["host", "relay", "player-1"] {
        assert!(
            Observer::connect(
                &root.0.join("private").join(role),
                &room.endpoint,
                false,
                512
            )
            .is_err()
        );
    }
    let other = provision("alder", "4");
    assert!(watch(&other, &room, 1, 512).is_err());
    fs::write(dir.join("role"), "observer-2")?;
    assert!(Observer::connect(&dir, &room.endpoint, false, 512).is_err());
    fs::write(dir.join("role"), "observer-1")?;
    for invalid in [63, 513] {
        assert!(watch(&root, &room, 1, invalid).is_err());
    }
    let mut views = (1..=4)
        .map(|n| watch(&root, &room, n, if n == 4 { 64 } else { 512 }))
        .collect::<io::Result<Vec<_>>>()?;
    assert!(watch(&root, &room, 1, 512).is_err());
    assert_eq!(views[3].view().actors.len(), 1);
    assert_eq!(views[3].view().actors[0].id, 4);
    for reader in &mut views {
        let seat = u64::from(reader.seat());
        assert!(
            reader
                .view()
                .actors
                .iter()
                .any(|a| a.kind == Kind::Player && a.id == seat && a.value != 0)
        );
        assert!(
            reader
                .view()
                .actors
                .iter()
                .all(|a| a.kind != Kind::Player || a.id == seat || a.value == 0)
        );
        assert_eq!(reader.poll()?.payload_bytes, 0);
    }
    let (_join, mut player) = root.builder(1, &room);
    assert_eq!(player.replica().cursor(), 0);
    assert_eq!(
        player.submit(order(&player, Task::Gather(100)))?.outcome,
        Outcome::Applied
    );
    let update = views[0].poll()?;
    assert!(matches!(
        update.update,
        Some(Update::Applied { baseline: 1, .. })
    ));
    views[0].request_full();
    assert!(matches!(
        views[0].poll()?.update,
        Some(Update::Applied { baseline: 0, .. })
    ));
    drop(views);
    drop(player);
    let end = room.host.stop();
    assert_eq!(end["tip"], Store::open(&root.0.join("world/alder"))?.tip());
    Ok(())
}

#[test]
fn killing_a_reader_does_not_report_a_player_failure_or_lose_a_commit() -> io::Result<()> {
    let root = provision("alder", "2");
    let mut room = root.start("host", false, &[]);
    let mut viewer = root.run(&[
        "observe",
        "private/observer-1",
        room.method,
        &room.endpoint,
        "128",
        "1200",
    ]);
    assert_eq!(viewer.message("observation")["seat"], 1);
    viewer.interrupt();

    let (mut join, mut builder) = root.builder(1, &room);
    let update = builder.submit(order(&builder, Task::Walk([0, 1])))?;
    assert_eq!(update.outcome, Outcome::Applied);
    drop(builder);
    assert!(join.finish());
    let until = Instant::now() + Duration::from_secs(5);
    let mut rejoined = loop {
        match watch(&root, &room, 1, 128) {
            Ok(reader) => break reader,
            Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(30)),
            Err(err) => return Err(err),
        }
    };
    assert!(rejoined.view().at > 0);
    writeln!(room.host.child.stdin.take().unwrap(), "stop")?;
    last(&mut rejoined)?;
    let end = room.host.message("stopped");
    assert!(room.host.finish());
    assert_eq!(end["drained"], true);
    assert_eq!(end["transport_errors"], 0);
    assert_eq!(end["observation_delivery"]["drained"], true);
    assert_eq!(end["observation_delivery"]["transport_errors"], 1);
    let store = Store::open(&root.0.join("world/alder"))?;
    assert_eq!(end["tip"], store.tip());
    assert_eq!(store.cursor(), rejoined.view().at);
    Ok(())
}

#[test]
fn a_relayed_observer_neither_starts_a_race_nor_occupies_a_builder_slot() -> io::Result<()> {
    let root = provision("race", "2");
    let mut room = root.start("host", true, &[]);
    let mut reader = watch(&root, &room, 2, 256)?;
    assert!(watch(&root, &room, 2, 256).is_err());
    let (_a, mut one) = root.builder(1, &room);
    assert!(!wait_for(&mut one, 1)?.running());
    assert_eq!(reader.poll()?.payload_bytes, 0);
    let (_b, mut two) = root.builder(2, &room);
    assert!(wait_for(&mut two, 3)?.running());
    assert_eq!(
        two.submit(order(&two, Task::Gather(101)))?.outcome,
        Outcome::Applied
    );
    assert!(reader.poll()?.payload_bytes > 0);
    let previous = reader.view().clone();
    room.relay.as_mut().unwrap().interrupt();
    assert!(reader.poll().is_err());
    assert!(reader.poll().is_err());
    assert_eq!(reader.view(), &previous);
    let failed = room.host.message("stopped");
    assert_eq!(failed["relay_lost"], true);
    assert!(room.host.finish());
    let expected = {
        let store = Store::open(&root.0.join("world/race"))?;
        assert_eq!(store.tip(), failed["tip"]);
        Subscription::new(&taktvale_settlement::observe::SCOPE, 2, 256)?.project(&Snapshot {
            camp: store.camp(),
            cursor: store.cursor(),
        })?
    };
    let mut room = root.start("resume", false, &[]);
    let mut reader = watch(&root, &room, 2, 256)?;
    assert_eq!(reader.view(), &expected);
    writeln!(room.host.child.stdin.take().unwrap(), "stop")?;
    last(&mut reader)?;
    assert_eq!(room.host.message("stopped")["tip"], failed["tip"]);
    assert!(room.host.finish());
    Ok(())
}

#[test]
fn observation_cli_counts_encrypted_bytes_and_finishes_a_paused_lobby() -> io::Result<()> {
    let root = provision("emberford", "2");
    let mut room = root.start("host", true, &[]);
    for (id, full) in [("private/observer-1", false), ("private/observer-2", true)] {
        let mut args = vec!["observe", id, room.method, &room.endpoint, "256", "4"];
        if full {
            args.push("--full");
        }
        let mut client = root.run(&args);
        for _ in 0..4 {
            let sample = client.message("observation");
            assert_eq!(sample["view"]["at"], 0);
        }
        let stats = client.message("observed");
        assert!(client.finish());
        assert_eq!(stats["relayed"], true);
        assert_eq!(stats["images"], if full { 4 } else { 1 });
        assert_eq!(stats["idle"], if full { 0 } else { 3 });
        assert_eq!(stats["framing_bytes"], 88);
        assert_eq!(
            stats["payload_bytes"].as_u64().unwrap() * if full { 1 } else { 4 },
            stats["full_view_bytes"]
        );
        assert!(
            stats["transport"]["received"].as_u64().unwrap()
                > stats["setup"]["received"].as_u64().unwrap()
                    + stats["payload_bytes"].as_u64().unwrap()
        );
    }
    let mut reader = watch(&root, &room, 1, 128)?;
    writeln!(room.host.child.stdin.take().unwrap(), "stop")?;
    last(&mut reader)?;
    let end = room.host.message("stopped");
    assert_eq!(end["cursor"], 0);
    assert_eq!(end["traffic"]["joined"], 0);
    assert!(room.host.finish());
    Ok(())
}

#[test]
fn a_relayed_expedition_publishes_committed_views_without_changing_the_replay() -> io::Result<()> {
    let root = provision("emberford", "2");
    let mut room = root.start("host", true, &["--until", "42"]);
    let mut reader = watch(&root, &room, 1, 512)?;
    let mut streams = Vec::new();
    for seat in 1..=2 {
        let (mut link, addr) = root.connect(&format!("private/player-{seat}"), &room);
        let log = Log::new(Mission::read(SAMPLE.as_bytes()).unwrap())?;
        let mut guest = Guest::connect_buffered(log, addr.port(), seat - 1)?;
        streams.push(thread::spawn(move || -> io::Result<_> {
            for _ in 0..42 {
                assert_eq!(guest.advance(None)?.players, 3);
            }
            assert!(link.finish());
            Ok(guest.log().save())
        }));
    }
    last(&mut reader)?;
    let server = room.host.message("stopped");
    assert!(room.host.finish());
    assert_eq!(server["traffic"]["receipts"], 2);
    assert_eq!(server["traffic"]["lost"], 0);
    let log = Log::open(&root.0.join("world/emberford"))?;
    for stream in streams {
        assert_eq!(stream.join().unwrap()?, log.save());
    }
    assert_eq!(log.boundary(), 42);
    let view =
        Subscription::new(&taktvale_expedition::observe::SCOPE, 1, 512)?.project(log.game())?;
    assert_eq!(view.phase, reader.view().phase);
    assert_eq!(view.actors, reader.view().actors);
    Ok(())
}
