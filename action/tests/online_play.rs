#![cfg(feature = "online-play")]
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};
use taktvale_expedition::{
    frontier::{Button, Input as Move},
    host::{self as expedition, Log, Voyage},
};
use taktvale_settlement::{
    Input, Item, Task,
    host::{Clock, Guest, Outcome, Race, Role, Store, Village},
};

const ONLINE: &str = env!("CARGO_BIN_EXE_taktvale-online");
const LOCAL: &str = "127.0.0.1:0";
const NEVER: fn() -> bool = || false;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "taktvale-play-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn issue(&self, game: &str, count: &str, dir: &str) -> bool {
        Command::new(ONLINE)
            .current_dir(&self.0)
            .args(["provision", game, count, dir])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }
    fn run(&self, args: &[&str]) -> Service {
        let mut child = Command::new(ONLINE)
            .current_dir(&self.0)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Service { child, rx }
    }
    fn connect(&self, id: &str, room: &Room) -> (Service, u16) {
        let join = self.run(&["join", id, room.method, &room.endpoint]);
        let port = join.message("waiting")["port"].as_u64().unwrap() as u16;
        (join, port)
    }
    fn builder(&self, n: u8, room: &Room) -> (Service, Guest) {
        let (join, port) = self.connect(&format!("private/player-{n}"), room);
        (join, enter(port, Role::Builder(n.into())).unwrap())
    }
    fn traveler(&self, seat: u8, room: &Room, ahead: bool) -> (Service, Traveler) {
        let (join, port) = self.connect(&format!("private/player-{seat}"), room);
        (join, Traveler::join(port, seat, ahead).unwrap())
    }
    fn expedition(&self) -> expedition::Recording {
        let log = Log::open(&self.0.join("world/emberford")).unwrap();
        log.recording().unwrap()
    }
    fn start(&self, stage: &str, relayed: bool, options: &[&str]) -> Room {
        let mut relay = relayed.then(|| self.run(&["relay", "private/relay", "--listen", LOCAL]));
        let remote = relay.as_mut().map(|p| p.endpoint("relaying"));
        let method = if relayed { "--relay" } else { "--listen" };
        let mut args = vec![
            stage,
            "private/host",
            "world",
            method,
            remote.as_deref().unwrap_or(LOCAL),
        ];
        args.extend(options);
        let mut host = self.run(&args);
        let endpoint = host.endpoint("hosting");
        Room {
            host,
            relay,
            endpoint,
            method: if relayed { "--relay" } else { "--direct" },
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Service {
    child: Child,
    rx: Receiver<String>,
}
impl Service {
    fn message(&self, event: &str) -> Value {
        let line = self.rx.recv_timeout(Duration::from_secs(25)).unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["event"], event);
        value
    }
    fn endpoint(&mut self, event: &str) -> String {
        self.message(event)["endpoint"].as_str().unwrap().to_owned()
    }
    fn finish(&mut self) -> bool {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.success();
            }
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "Play process did not stop"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn stop(&mut self) -> Value {
        writeln!(self.child.stdin.take().unwrap(), "stop").unwrap();
        let result = self.message("stopped");
        assert!(self.finish());
        result
    }
    fn interrupt(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

struct Room {
    host: Service,
    relay: Option<Service>,
    method: &'static str,
    endpoint: String,
}

struct Traveler(expedition::Guest);

impl Traveler {
    fn join(port: u16, seat: u8, ahead: bool) -> io::Result<Self> {
        expedition::Guest::join(port, seat - 1, ahead, &mut None, NEVER).map(Self)
    }

    fn at(&self) -> u32 {
        self.0.log().boundary()
    }

    fn save(&self) -> expedition::Recording {
        self.0.log().recording().unwrap()
    }

    fn finish(mut self, mut see: impl FnMut(u32)) -> io::Result<Self> {
        while !self.0.ended() {
            for turn in self.0.next(|| None, NEVER)? {
                assert_eq!(turn.players, 3);
            }
            see(self.at());
        }
        assert!(self.0.traffic().receipts > 0);
        Ok(self)
    }
}

fn enter(port: u16, role: Role) -> io::Result<Guest> {
    Guest::join(port, role, &mut None, NEVER)
}

fn sync(guest: &mut Guest) -> io::Result<Option<Race>> {
    let update = guest.request(None)?;
    assert_eq!(update.outcome, Outcome::Synced);
    Ok(update.race)
}

fn submit(guest: &mut Guest, input: Input) -> io::Result<Outcome> {
    Ok(guest.request(Some(input))?.outcome)
}

fn issue(guest: &mut Guest, task: Task) -> io::Result<Outcome> {
    let input = order(guest, task);
    submit(guest, input)
}

fn order(guest: &Guest, task: Task) -> Input {
    let Role::Builder(id) = guest.role() else {
        unreachable!()
    };
    Input::Issue(guest.camp().next(id, task).unwrap())
}

fn wait_for(guest: &mut Guest, mask: u8) -> io::Result<Race> {
    let start = Instant::now();
    loop {
        let race = sync(guest)?.unwrap();
        if race.connected == mask {
            return Ok(race);
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn lobby_reopens_a_direct_game_through_the_relay() {
    let root = Scratch::new();
    let play = |answers: String, event: &str| {
        let mut app = root.run(&["lobby"]);
        writeln!(app.child.stdin.as_mut().unwrap(), "{answers}").unwrap();
        for _ in 0..24 {
            let line = app.rx.recv_timeout(Duration::from_secs(15)).unwrap();
            // A prompt stays on the same line as the first JSON reply on piped input.
            if let Some(start) = line.find('{') {
                let reply: Value = serde_json::from_str(&line[start..]).unwrap();
                assert_eq!(reply["event"], event);
                return (app, reply);
            }
        }
        panic!("Missing lobby response for {event}")
    };
    let private = root.0.join("room invitations");
    let host = private.join("host");
    let world = root.0.join("world save");
    let (mut create, issued) = play(format!("1\n3\n\"{}\"", private.display()), "issued");
    assert_eq!(issued["game"], "race");
    assert_eq!(issued["seats"], 2);
    assert!(create.finish());

    let paths = format!("\"{}\"\n\"{}\"", host.display(), world.display());
    let (mut first, direct) = play(format!("2\n{paths}\n1\n{LOCAL}"), "hosting");
    assert_eq!(direct["relayed"], false);
    let saved = first.stop();
    let (mut relay, ready) = play(
        format!("5\n\"{}\"\n{LOCAL}", private.join("relay").display()),
        "relaying",
    );
    let endpoint = ready["endpoint"].as_str().unwrap();
    let (mut second, resumed) = play(format!("3\n{paths}\n2\n{endpoint}"), "hosting");
    assert_eq!(resumed["relayed"], true);
    assert_eq!(resumed["cursor"], saved["cursor"]);
    let reopened = second.stop();
    assert_eq!(reopened["tip"], saved["tip"]);
    assert_eq!(reopened["state"], saved["state"]);
    relay.stop();
}

#[test]
fn a_race_requires_both_seats_and_survives_relay_loss_and_restart() -> io::Result<()> {
    let root = Scratch::new();
    assert!(!root.issue("race", "3", "private"));
    assert!(root.issue("race", "2", "private"));
    assert!(!root.issue("race", "2", "private"));
    let mut room = root.start("host", true, &[]);
    let (_a, mut p1) = root.builder(1, &room);
    assert_eq!(p1.clock(), Clock::Race);
    let first = order(&p1, Task::Gather(100));
    assert_eq!(submit(&mut p1, first)?, Outcome::Forbidden);
    let (_b, mut p2) = root.builder(2, &room);
    assert!(wait_for(&mut p1, 3)?.running());
    assert_eq!(issue(&mut p1, Task::Gather(102))?, Outcome::Forbidden);
    assert_eq!(submit(&mut p2, first)?, Outcome::Forbidden);
    assert_eq!(submit(&mut p1, first)?, Outcome::Applied);
    assert_eq!(submit(&mut p1, first)?, Outcome::Duplicate);
    assert_eq!(issue(&mut p2, Task::Gather(101))?, Outcome::Applied);
    assert_eq!(sync(&mut p1)?.unwrap().winner, None);
    assert_eq!(p1.camp().players()[0].pack[0], 1);
    let players = p1.camp().players().to_owned();
    room.relay.as_mut().unwrap().interrupt();
    assert!(sync(&mut p1).is_err());
    assert!(sync(&mut p2).is_err());
    let failed = room.host.message("stopped");
    assert_eq!(failed["relay_lost"], true);
    assert_eq!(failed["drained"], false);
    assert!(room.host.finish());
    let mut next = root.start("resume", false, &[]);
    let (_a, mut p1) = root.builder(1, &next);
    assert_eq!(p1.camp().players(), &players);
    let (_duplicate, addr) = root.connect("private/player-1", &next);
    assert_eq!(
        enter(addr, Role::Builder(1)).err().unwrap().kind(),
        io::ErrorKind::AddrInUse
    );
    let (_b, mut p2) = root.builder(2, &next);
    let mut race = wait_for(&mut p2, 3)?;
    assert_eq!(issue(&mut p2, Task::Gather(101))?, Outcome::Forbidden);
    for task in [
        Task::Gather(100),
        Task::Gather(100),
        Task::Craft(Item::Board),
        Task::Craft(Item::Axe),
        Task::Gather(100),
        Task::Gather(100),
        Task::Craft(Item::Board),
        Task::Craft(Item::Board),
    ] {
        assert_eq!(race.winner, None);
        let input = order(&p2, task);
        let update = p2.request(Some(input))?;
        assert_eq!(update.outcome, Outcome::Applied);
        race = update.race.unwrap();
    }
    assert_eq!(race.winner, Some(2));
    assert_eq!(race.boards, [0, 2]);
    assert_eq!(race.axes, [0, 1]);
    assert_eq!(sync(&mut p1)?, Some(race));
    assert_eq!(issue(&mut p1, Task::Gather(100))?, Outcome::Forbidden);
    let tip = p1.store().tip();
    assert_eq!(p2.store().tip(), tip);
    assert_eq!(next.host.stop()["tip"], tip);
    let save = Store::open(&root.0.join("world/race"))?;
    assert_eq!(save.tip(), tip);
    assert_eq!(Race::standings(save.camp(), 0).winner, Some(2));
    assert!(save.camp().ledger().balanced);
    Ok(())
}

#[test]
fn another_room_a_reserved_seat_and_plaintext_cannot_take_control() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("alder", "4", "private"));
    assert!(root.issue("alder", "4", "other"));
    let mut room = root.start("host", false, &[]);
    let mut plain = TcpStream::connect(&room.endpoint)?;
    plain.set_read_timeout(Some(Duration::from_secs(5)))?;
    plain.write_all(&[0; 80])?;
    let mut b = [0; 8];
    use std::io::Read;
    if let Ok(n) = plain.read(&mut b) {
        assert!(n == 0 || b[0] == 21);
    }
    let (mut bad, addr) = root.connect("other/player-1", &room);
    assert!(enter(addr, Role::Builder(1)).is_err());
    assert!(!bad.finish());
    for role in [Role::Builder(2), Role::Observer, Role::Director] {
        let (_j, addr) = root.connect("private/player-1", &room);
        assert!(enter(addr, role).is_err());
    }
    let (_j, mut p1) = root.builder(1, &room);
    let (_dup, addr) = root.connect("private/player-1", &room);
    assert!(enter(addr, Role::Builder(1)).is_err());
    let (_k, mut p2) = root.builder(2, &room);
    let (_l, mut p3) = root.builder(3, &room);
    let (_m, mut p4) = root.builder(4, &room);
    let cmd = order(&p2, Task::Gather(100));
    assert_eq!(submit(&mut p1, cmd)?, Outcome::Forbidden);
    assert_eq!(submit(&mut p2, cmd)?, Outcome::Applied);
    assert_eq!(issue(&mut p1, Task::Gather(101))?, Outcome::Applied);
    for client in [&mut p1, &mut p2, &mut p3, &mut p4] {
        assert!(sync(client)?.is_none());
        assert_eq!(client.camp().players()[0].pack[1], 1);
        assert_eq!(client.camp().players()[1].pack[0], 1);
    }
    let report = room.host.stop();
    assert_eq!(
        report["tip"],
        Store::open(&root.0.join("world/alder"))?.tip()
    );
    Ok(())
}

#[test]
fn two_players_relay_an_expedition_then_rejoin_directly_from_tick_zero() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("emberford", "2", "private"));
    for (verb, relay, first, last) in [("host", true, 0, 24), ("resume", false, 24, 63)] {
        let mut room = root.start(verb, relay, &["--until", &last.to_string()]);
        if !relay {
            let (_bad, port) = root.connect("private/player-1", &room);
            assert!(Traveler::join(port, 2, false).is_err());
        }
        let (mut a, one) = root.traveler(1, &room, false);
        let (mut b, two) = root.traveler(2, &room, false);
        assert_eq!((one.at(), two.at()), (first, first));
        let second = thread::spawn(move || two.finish(|_| {}));
        let one = one.finish(|_| {})?;
        let save = second.join().unwrap()?.save();
        assert_eq!(save, one.save());
        assert_eq!(save.local().tick, last);
        let report = room.host.message("stopped");
        assert_eq!(report["cursor"], last);
        assert_eq!(report["traffic"]["joined"], 2);
        assert_eq!(report["state"], save.local().state);
        assert!(room.host.finish());
        assert_eq!(save, root.expedition());
        assert!(a.finish());
        assert!(b.finish());
    }
    Ok(())
}

#[test]
fn a_host_must_reserve_its_seats_before_creating_a_world() {
    let root = Scratch::new();
    assert!(root.issue("emberford", "2", "private"));
    assert!(root.issue("emberford", "2", "other"));
    let mut relay = root.run(&["relay", "private/relay", "--listen", LOCAL]);
    let endpoint = relay.endpoint("relaying");
    for role in ["other/host", "private/player-1", "private/relay"] {
        let mut rejected = root.run(&["host", role, "no-world", "--relay", &endpoint]);
        assert!(!rejected.finish());
        assert!(rejected.rx.try_recv().is_err());
        assert!(!root.0.join("no-world").exists());
    }
    let mut host = root.run(&["host", "private/host", "world", "--relay", &endpoint]);
    assert_eq!(host.message("hosting")["cursor"], 0);
    let mut second = root.run(&["host", "private/host", "duplicate", "--relay", &endpoint]);
    assert!(!second.finish());
    assert!(!root.0.join("duplicate").exists());
    assert_eq!(host.stop()["cursor"], 0);
}

#[test]
fn a_player_can_reclaim_a_lobby_seat_after_losing_a_connection() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("emberford", "2", "private"));
    let mut room = root.start("host", false, &["--until", "1"]);
    let (mut first, waiting) = root.traveler(1, &room, false);
    let waiter = thread::spawn(move || waiting.finish(|_| {}));
    thread::sleep(Duration::from_millis(50));
    first.interrupt();
    assert!(waiter.join().unwrap().is_err());

    let start = Instant::now();
    let (mut replacement, one) = loop {
        let (join, port) = root.connect("private/player-1", &room);
        if let Ok(guest) = Traveler::join(port, 1, false) {
            break (join, guest);
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(25));
    };
    let (mut last, two) = root.traveler(2, &room, false);
    let reply = thread::spawn(move || two.finish(|_| {}));
    assert_eq!(one.finish(|_| {})?.at(), 1);
    assert_eq!(reply.join().unwrap()?.at(), 1);
    let end = room.host.message("stopped");
    assert_eq!(end["cursor"], 1);
    assert_eq!(end["traffic"]["lost"], 1);
    assert_eq!(end["traffic"]["joined"], 3);
    assert!(room.host.finish());
    assert!(replacement.finish());
    assert!(last.finish());
    Ok(())
}

#[test]
fn an_expedition_seat_can_rejoin_while_the_other_player_keeps_advancing() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("emberford", "2", "private"));
    for (verb, relay) in [("host", false), ("resume", true)] {
        let mut room = root.start(verb, relay, &[]);
        let (mut a, mut one) = root.traveler(1, &room, relay);
        let (mut b, mut two) = root.traveler(2, &room, relay);
        let (gap, observed) = mpsc::channel();
        let first = thread::spawn(move || -> io::Result<Traveler> {
            while !one.0.ended() {
                for turn in one.0.next(|| None, NEVER)? {
                    if turn.players == 1 {
                        let _ = gap.send(one.at());
                    }
                }
            }
            Ok(one)
        });
        let start = two.at();
        while two.at() < start + 5 {
            for turn in two.0.next(|| None, NEVER)? {
                assert_eq!(turn.players, 3);
            }
        }
        b.interrupt();
        drop(two);
        let missing = observed.recv_timeout(Duration::from_secs(10)).unwrap();
        let (mut replacement, again) = root.traveler(2, &room, relay);
        let joined = again.at();
        assert!(joined >= missing);
        let mut signal = room.host.child.stdin.take();
        let again = again.finish(|at| {
            if at >= joined + 7
                && let Some(mut pipe) = signal.take()
            {
                writeln!(pipe, "stop").unwrap();
            }
        })?;
        assert_eq!(first.join().unwrap()?.save(), again.save());
        let report = room.host.message("stopped");
        assert_eq!(report["cursor"], again.at());
        assert_eq!(report["traffic"]["joined"], 3);
        assert_eq!(report["traffic"]["lost"], 1);
        assert_eq!(report["traffic"]["receipts"], 2);
        assert_eq!(report["drained"], true);
        assert!(room.host.finish() && a.finish() && replacement.finish());
        assert_eq!(root.expedition(), again.save());
    }
    Ok(())
}

#[test]
fn an_invite_binds_the_issuer_the_game_and_one_key() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("alder", "2", "private"));
    let invite = root.0.join("private/player-1");
    let manifest = invite.join("room.json");
    let roster: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    let mut wrong = roster.clone();
    wrong["game"] = Value::from("race");
    fs::write(&manifest, serde_json::to_vec(&wrong)?)?;
    let mut room = root.start("host", false, &[]);
    let (mut join, address) = root.connect("private/player-1", &room);
    assert!(enter(address, Role::Builder(1)).is_err());
    assert!(!join.finish());
    fs::write(&manifest, serde_json::to_vec(&roster)?)?;
    fs::write(invite.join("role"), "player-2")?;
    let mut forged = root.run(&["join", "private/player-1", "--direct", &room.endpoint]);
    assert!(!forged.finish());
    assert!(forged.rx.try_recv().is_err());
    let (_valid, mut second) = root.builder(2, &room);
    assert_eq!(sync(&mut second)?, None);
    room.host.stop();
    Ok(())
}

#[test]
fn active_relay_pairs_keep_their_reservations_until_disconnect() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("alder", "2", "private"));
    let mut room = root.start("host", true, &[]);
    let (_a, mut p1) = root.builder(1, &room);
    let (_b, mut p2) = root.builder(2, &room);
    let mut duplicate = root.run(&["host", "private/host", "other", "--relay", &room.endpoint]);
    assert!(duplicate.rx.recv_timeout(Duration::from_secs(10)).is_err());
    assert!(!duplicate.finish());
    assert!(!root.0.join("other").exists());
    let (mut extra, addr) = root.connect("private/player-1", &room);
    assert!(enter(addr, Role::Builder(1)).is_err());
    assert!(!extra.finish());
    assert_eq!(issue(&mut p1, Task::Gather(100))?, Outcome::Applied);
    assert_eq!(sync(&mut p2)?, None);
    assert_eq!(p2.camp().players()[0].pack[0], 1);
    room.host.stop();
    Ok(())
}

#[test]
fn a_restarted_host_can_reclaim_a_silent_relay_pair() -> io::Result<()> {
    use std::net::{Shutdown, TcpListener};

    let root = Scratch::new();
    assert!(root.issue("race", "2", "private"));
    let mut relay = root.run(&["relay", "private/relay", "--listen", LOCAL]);
    let endpoint = relay.endpoint("relaying");
    let listener = TcpListener::bind(LOCAL)?;
    let entry = listener.local_addr()?.to_string();
    let host = root.run(&["host", "private/host", "world", "--relay", &entry]);

    // Forward the control connection and both reservations. Hold the relay
    // ends open even after the host dies, as with a network black hole.
    let mut held = Vec::new();
    let mut pipes = Vec::new();
    listener.set_nonblocking(true)?;
    let until = Instant::now() + Duration::from_secs(15);
    while held.len() < 3 {
        let (client, _) = match listener.accept() {
            Ok(pair) => pair,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < until => {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(e) => return Err(e),
        };
        let upstream = TcpStream::connect(&endpoint)?;
        for socket in [&client, &upstream] {
            socket.set_nonblocking(false)?;
            socket.set_nodelay(true)?;
            socket.set_read_timeout(Some(Duration::from_secs(30)))?;
            socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        }
        for (mut src, mut dst) in [
            (client.try_clone()?, upstream.try_clone()?),
            (upstream.try_clone()?, client),
        ] {
            pipes.push(thread::spawn(move || {
                let _ = io::copy(&mut src, &mut dst);
            }));
        }
        held.push(upstream);
    }
    host.message("hosting");
    let mut room = Room {
        host,
        relay: None,
        endpoint,
        method: "--relay",
    };
    let (_old, mut player) = root.builder(1, &room);
    assert_eq!(sync(&mut player)?.unwrap().connected, 1);
    room.host.interrupt();
    held[0].shutdown(Shutdown::Both)?;

    // The relay processes the loss of the control stream asynchronously.
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let mut replacement =
            root.run(&["resume", "private/host", "world", "--relay", &room.endpoint]);
        match replacement.rx.recv_timeout(Duration::from_secs(10)) {
            Ok(line) => {
                assert_eq!(serde_json::from_str::<Value>(&line)?["event"], "hosting");
                room.host = replacement;
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) if Instant::now() < until => {
                assert!(!replacement.finish());
                thread::sleep(Duration::from_millis(100));
            }
            _ => panic!("The interrupted host still owns a relay seat"),
        }
    }
    let (_new, mut again) = root.builder(1, &room);
    assert_eq!(sync(&mut again)?.unwrap().connected, 1);
    assert!(sync(&mut player).is_err());
    room.host.stop();
    relay.stop();
    for pipe in pipes {
        pipe.join().unwrap();
    }
    Ok(())
}

#[test]
fn a_player_may_leave_with_unread_news() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("race", "2", "private"));
    let mut room = root.start("host", false, &[]);
    let (mut left, one) = root.builder(1, &room);
    let (mut right, mut two) = root.builder(2, &room);
    drop(one);
    assert!(left.finish());
    wait_for(&mut two, 2)?;
    let (_left, _one) = root.builder(1, &room);
    thread::sleep(Duration::from_millis(500));
    drop(two);
    assert!(right.finish());
    assert_eq!(room.host.stop()["transport_errors"], 0);
    Ok(())
}

#[test]
fn race_timber_is_reserved_even_after_an_odd_harvest() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("race", "2", "private"));
    let mut room = root.start("host", false, &[]);
    let (_a, mut one) = root.builder(1, &room);
    let (_b, mut two) = root.builder(2, &room);
    wait_for(&mut one, 3)?;
    for builder in [&mut one, &mut two] {
        for task in [
            Task::Gather(100),
            Task::Gather(100),
            Task::Gather(100),
            Task::Gather(101),
            Task::Craft(Item::Board),
        ] {
            assert_eq!(issue(builder, task)?, Outcome::Applied);
        }
        let axe = Task::Craft(Item::Axe);
        assert_eq!(issue(builder, axe)?, Outcome::Forbidden);
        for task in [Task::Gather(100), axe, Task::Gather(100)] {
            assert_eq!(issue(builder, task)?, Outcome::Applied);
        }
        assert_eq!(issue(builder, Task::Gather(100))?, Outcome::Forbidden);
    }
    let _ = sync(&mut one)?;
    for player in &one.camp().players()[..2] {
        assert_eq!(player.pack[Item::Timber as usize], 4);
        assert_eq!(player.pack[Item::Axe as usize], 1);
    }
    for n in 1..=2 {
        let board = order(&one, Task::Craft(Item::Board));
        let turn = one.request(Some(board))?;
        assert_eq!(turn.race.unwrap().winner, (n == 2).then_some(1));
    }
    assert_eq!(sync(&mut two)?.unwrap().winner, Some(1));
    assert!(room.host.stop()["drained"].is_boolean());
    Ok(())
}

#[test]
fn a_console_pause_collects_both_receipts_without_committing_the_input_queue() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("emberford", "2", "private"));
    for (verb, relay) in [("host", true), ("resume", false)] {
        let mut room = root.start(verb, relay, &[]);
        let (mut a, one) = root.traveler(1, &room, relay);
        let (mut b, two) = root.traveler(2, &room, relay);
        let start = one.at();
        let mut signal = room.host.child.stdin.take();
        let right = thread::spawn(move || two.finish(|_| {}));
        let left = one.finish(|at| {
            if at >= start + 9
                && let Some(mut pipe) = signal.take()
            {
                writeln!(pipe, "stop").unwrap();
            }
        })?;
        assert_eq!(left.save(), right.join().unwrap()?.save());
        assert!(left.at() >= start + 9);
        let report = room.host.message("stopped");
        assert_eq!(report["cursor"], left.at());
        assert_eq!(report["traffic"]["lost"], 0);
        assert_eq!(report["traffic"]["receipts"], 2);
        assert_eq!(report["drained"], true);
        assert!(room.host.finish() && a.finish() && b.finish());
        assert_eq!(left.save(), root.expedition());
    }
    Ok(())
}

#[test]
fn relayed_manual_input_preserves_order_and_discards_the_uncommitted_tail() -> io::Result<()> {
    let root = Scratch::new();
    assert!(root.issue("emberford", "2", "private"));
    let commands = [
        Move {
            x: 1,
            z: -1,
            button: Button::Use,
        },
        Move {
            x: -1,
            z: 0,
            button: Button::Jump,
        },
    ];
    for (verb, first, last) in [("host", 0, 9), ("resume", 9, 17)] {
        let mut room = root.start(verb, true, &["--until", &last.to_string()]);
        room.endpoint = room.endpoint.replacen("127.0.0.1", "localhost", 1);
        let (mut a, mut one) = root.traveler(1, &room, true);
        let (mut b, two) = root.traveler(2, &room, true);
        assert_eq!((one.at(), two.at()), (first, first));
        let peer = thread::spawn(move || two.finish(|_| {}));
        let mut orders = commands.iter().copied().cycle();
        let mut played = vec![];
        while !one.0.ended() {
            let turns = one.0.next(|| orders.next(), NEVER)?;
            assert!(turns.iter().all(|turn| turn.players == 3));
            played.extend(turns.iter().map(|turn| turn.commands[0]));
        }
        assert_eq!(played.len() as u32, last - first);
        assert!(played.iter().eq(commands.iter().cycle().take(played.len())));
        let save = peer.join().unwrap()?.save();
        assert_eq!(save, one.save());
        let report = room.host.message("stopped");
        assert_eq!(report["traffic"]["lost"], 0);
        assert_eq!(report["drained"], true);
        assert_eq!(report["cursor"], last);
        assert!(room.host.finish());
        assert!(a.finish() && b.finish());
        assert_eq!(root.expedition(), save);
    }
    Ok(())
}

#[path = "online_play/observations.rs"]
mod observations;
