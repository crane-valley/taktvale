use std::{
    fs,
    io::{self, Write},
    net::TcpStream,
    path::PathBuf,
    process::Command,
    sync::mpsc,
    thread,
    time::Duration,
};
use taktvale_expedition::frontier::{
    self,
    crew::{Guest, Host, Log},
};
use taktvale_host::replication::{MAX_BYTES, MIN_BYTES, Subscriber, Subscription, Update};
use taktvale_settlement::observe::Snapshot;
use taktvale_settlement::{
    self,
    store::{
        Store,
        session::{Client, Clock, Outcome, Role, Server, endpoint},
    },
};

fn during_lobby<T: Send>(
    host: &mut Host,
    f: impl FnOnce() -> io::Result<T> + Send,
) -> io::Result<T> {
    thread::scope(|scope| {
        let reader = scope.spawn(f);
        while !reader.is_finished() {
            host.poll()?;
            thread::sleep(Duration::from_millis(2));
        }
        reader.join().unwrap()
    })
}

#[test]
fn expedition_observers_do_not_occupy_seats_or_change_the_recording() -> io::Result<()> {
    let mut mission = frontier::Mission::read(frontier::SAMPLE.as_bytes()).unwrap();
    mission.ticks = 16;
    let mut host = Host::bind(Log::new(mission.clone())?, 0, 2, true)?;
    let port = host.port()?;
    assert!(host.enable_observations(0, Duration::from_secs(3)).is_err());
    let feed = host.enable_observations(0, Duration::from_secs(2))?;
    assert_ne!(feed, port);
    assert!(host.enable_observations(0, Duration::ZERO).is_err());

    let mut slow = TcpStream::connect(("127.0.0.1", feed))?;
    slow.write_all(b"TV")?;
    let sub = Subscription::new(&taktvale_expedition::observe::SCOPE, 1, MAX_BYTES)?;
    let (mut camera, first) = during_lobby(&mut host, || Subscriber::connect(feed, sub))?;
    assert!(matches!(
        first.update,
        Some(Update::Applied { baseline: 0, .. })
    ));
    assert_eq!(*camera.view(), sub.project(host.log().game())?);
    let command = during_lobby(&mut host, || {
        Command::new(env!("CARGO_BIN_EXE_taktvale-party"))
            .args(["observe", "emberford", &feed.to_string(), "4", "64", "2"])
            .output()
    })?;
    assert!(command.status.success(), "{:?}", command.stderr);
    let lines = String::from_utf8(command.stdout).unwrap();
    let rows: Vec<serde_json::Value> = lines
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(rows[0]["view"]["actors"][0]["id"], 4);
    assert_eq!(rows[1]["sample"]["payload_bytes"], 0);
    assert_eq!(rows[2]["payload_bytes"], MIN_BYTES);
    assert_eq!(host.connected(), 0);

    let guest = thread::spawn(move || -> io::Result<_> {
        let mut client = Guest::connect(Log::new(mission)?, port, 1)?;
        while !client.log().done() {
            client.advance(None)?;
        }
        Ok(client.log().save())
    });
    host.wait(Duration::from_secs(8))?;
    for _ in 0..4 {
        host.advance(Some(frontier::Input {
            x: 1,
            ..Default::default()
        }))?;
    }
    let update = during_lobby(&mut host, || camera.poll())?;
    assert!(matches!(
        update.update,
        Some(Update::Applied { baseline: 1, .. })
    ));
    assert_eq!(*camera.view(), sub.project(host.log().game())?);
    let closing = thread::spawn(move || -> io::Result<_> {
        while !camera.poll()?.ended {}
        assert!(camera.poll().is_err());
        Ok(camera.view().clone())
    });
    while !host.log().done() {
        assert_eq!(host.advance(None)?.players, 3);
    }
    let seen = closing.join().unwrap()?;
    let expected = sub.project(host.log().game())?;
    assert_eq!(seen.phase, expected.phase);
    assert_eq!(seen.actors, expected.actors);
    assert_eq!(guest.join().unwrap()?, host.log().save());
    let traffic = host.traffic();
    assert_eq!(
        (
            traffic.receipts,
            traffic.joined,
            traffic.lost,
            traffic.rejected
        ),
        (1, 1, 0, 0)
    );
    Ok(())
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn settlement_views_follow_commits_without_delivering_or_repeating_an_order() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("taktvale-view-{}", std::process::id()));
    fs::create_dir(&root)?;
    let owner = Scratch(root);
    let path = owner.0.join("world");
    let plan = taktvale_settlement::Plan::read(include_bytes!(
        "../settlement/tests/published/hearthstead.json"
    ))
    .unwrap();
    let store = Store::create(&path, plan.map.clone())?;
    let mut server = Server::bind(store, endpoint("127.0.0.1:0")?, Clock::Guided)?;
    let port = server.enable_observations(0, Duration::from_secs(2))?;
    let addr = server.local_addr()?;
    let sub = Subscription::new(&taktvale_settlement::observe::SCOPE, 1, MAX_BYTES)?;
    let other = Subscription::new(&taktvale_settlement::observe::SCOPE, 4, 128)?;
    let (shutdown, stop) = mpsc::channel::<()>();
    let tip = thread::scope(|scope| -> io::Result<_> {
        let host = scope.spawn(move || {
            let mut server = server;
            server.run(|| !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)))
        });
        let _closed_on_unwind = shutdown;
        let (mut one, _) = Subscriber::connect(port, sub)?;
        let (mut four, initial) = Subscriber::connect(port, other)?;
        assert!(initial.payload_bytes <= 128);
        assert_ne!(one.view(), four.view());
        assert!(
            Subscriber::connect(
                port,
                Subscription::new(&taktvale_expedition::observe::SCOPE, 1, MAX_BYTES)?
            )
            .is_err()
        );
        let mut builder = Client::join(addr, Role::Builder(1))?;
        let before = builder.replica().tip();
        assert!(one.poll()?.update.is_none());
        assert_eq!(builder.sync()?.outcome, Outcome::Synced);
        assert_eq!(builder.replica().tip(), before);
        assert_eq!(builder.submit(plan.inputs[0])?.outcome, Outcome::Applied);
        assert!(matches!(
            one.poll()?.update,
            Some(Update::Applied { baseline: 1, .. })
        ));
        assert_eq!(
            *one.view(),
            sub.project(&Snapshot {
                camp: builder.replica().camp(),
                cursor: 1
            })?
        );
        four.request_full();
        let sample = four.poll()?;
        assert!(matches!(
            sample.update,
            Some(Update::Applied { baseline: 0, .. })
        ));
        assert_eq!(
            *four.view(),
            other.project(&Snapshot {
                camp: builder.replica().camp(),
                cursor: 1
            })?
        );
        drop(one);
        let (mut next, sample) = Subscriber::connect(port, sub)?;
        assert!(matches!(
            sample.update,
            Some(Update::Applied {
                sequence: 1,
                baseline: 0,
                ..
            })
        ));
        assert_eq!(builder.replica().cursor(), 1);
        assert_eq!(builder.submit(plan.inputs[1])?.outcome, Outcome::Applied);
        assert!(next.poll()?.update.is_none());
        let tip = builder.replica().tip();
        drop(four);
        next.request_full();
        drop(_closed_on_unwind);
        let mut final_sample = next.poll()?;
        while !final_sample.ended {
            final_sample = next.poll()?;
        }
        assert_eq!(next.view().at, 2);
        assert!(next.poll().is_err());
        host.join().unwrap()?;
        Ok(tip)
    })?;
    let recovered = Store::open(&path)?;
    assert_eq!(recovered.cursor(), 2);
    assert_eq!(recovered.tip(), tip);
    let mut reference = Store::create(&owner.0.join("reference"), plan.map.clone())?;
    reference.run_plan(&plan, 2)?;
    assert_eq!(reference.tip(), tip);
    Ok(())
}
