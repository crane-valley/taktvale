//! Separate processes, directories, supervisor pipes and peer listeners.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use taktvale_action::{
    frontier::{
        Button, Effect, Input, Journal, Mission, SAMPLE,
        world::{WorldJournal, WorldSave},
    },
    space3::{METRE, Position, WorldAnchor, WorldTick},
};

#[path = "region_quorum/routing.rs"]
mod routing;

const GROUP: &str = "eca80ab13760415f94afc42fb01e1eab";
const IDS: [&str; 3] = ["a", "b", "c"];

struct Server {
    process: Child,
    output: BufReader<ChildStdout>,
}

impl Server {
    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
            "voter exited"
        );
        serde_json::from_str(&line).unwrap()
    }

    fn send(&mut self, request: &Value) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{request}").unwrap();
    }

    fn run(&mut self, request: &Value) -> Value {
        self.send(request);
        self.read()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Fleet {
    dir: PathBuf,
    ports: [u16; 3],
    servers: [Option<Server>; 3],
    automatic: bool,
    tls: bool,
}

fn listener() -> TcpListener {
    use std::io::ErrorKind;

    // A stopped peer still owns its address for the rest of the test. Binding
    // port zero can hand it to a parallel fleet before the peer restarts.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    const BASE: usize = 16_384;
    const COUNT: usize = 16_384;
    let start = std::process::id() as usize % COUNT;
    for _ in 0..256 {
        let offset = NEXT.fetch_add(1, Ordering::Relaxed);
        assert!(offset < COUNT, "Exhausted test addresses");
        // An odd stride visits each slot once and skips contiguous exclusions.
        let port = (BASE + (start + 257 * offset) % COUNT) as u16;
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(socket) => return socket,
            Err(e) if matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied) => {}
            Err(e) => panic!("Cannot reserve a voter address: {e}"),
        }
    }
    panic!("No available voter address")
}

fn listeners() -> [TcpListener; 3] {
    std::array::from_fn(|_| listener())
}

#[test]
fn later_fleets_skip_the_addresses_of_stopped_peers() {
    let group = listeners();
    let reserved = group.each_ref().map(|s| s.local_addr().unwrap());
    drop(group);
    for _ in 0..4 {
        for socket in listeners() {
            assert!(!reserved.contains(&socket.local_addr().unwrap()));
        }
    }
}

impl Fleet {
    fn new(seed: &WorldSave) -> Self {
        Self::launch(seed, false)
    }

    fn launch(seed: &WorldSave, automatic: bool) -> Self {
        let (mut fleet, listeners, _) = Self::bootstrap(seed, automatic);
        for (i, listener) in listeners.into_iter().enumerate() {
            drop(listener);
            fleet.start(i);
        }
        fleet
    }

    fn bootstrap(seed: &WorldSave, automatic: bool) -> (Self, [TcpListener; 3], String) {
        static RUN: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "taktvale-live-{}-{}",
            std::process::id(),
            RUN.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let listeners = listeners();
        let fleet = Self {
            dir,
            ports: listeners.each_ref().map(|l| l.local_addr().unwrap().port()),
            servers: [None, None, None],
            automatic,
            tls: false,
        };
        fs::write(
            fleet.dir.join("seed.json"),
            serde_json::to_vec(seed).unwrap(),
        )
        .unwrap();
        let mut cluster = None;
        for id in IDS {
            let out = fleet
                .party()
                .args(["bootstrap", id, id, GROUP, "seed.json"])
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
            let id = reply["local"]["cluster"].as_str().unwrap();
            assert_eq!(cluster.get_or_insert_with(|| id.to_owned()), id);
        }
        fs::remove_file(fleet.dir.join("seed.json")).unwrap();
        (fleet, listeners, cluster.unwrap())
    }

    fn party(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_taktvale-party"));
        command.current_dir(&self.dir).args(["frontier", "regions"]);
        command
    }

    fn identity(&self, name: &str) -> Vec<String> {
        if self.tls {
            vec!["--tls".into(), format!("identities/{name}")]
        } else {
            vec![]
        }
    }

    fn start(&mut self, i: usize) {
        self.start_at(i, self.ports);
    }

    fn start_at(&mut self, i: usize, ports: [u16; 3]) {
        self.start_from(i, ports, IDS[i]);
    }

    fn start_from(&mut self, i: usize, ports: [u16; 3], root: &str) {
        assert!(self.servers[i].is_none());
        let mut child = self
            .party()
            .args(["serve", root, IDS[i], GROUP])
            .args(ports.map(|p| p.to_string()))
            .args(self.automatic.then_some("--auto-failover"))
            .args(self.identity(IDS[i]))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut server = Server {
            process: child,
            output,
        };
        let ready = server.read();
        assert_eq!(ready["op"], "ready", "{ready}");
        assert_eq!(ready["local"]["member"], IDS[i]);
        assert_eq!(ready["local"].get("monitor").is_some(), self.automatic);
        self.servers[i] = Some(server);
    }

    fn server(&mut self, i: usize) -> &mut Server {
        self.servers[i].as_mut().unwrap()
    }

    fn status(&mut self, i: usize) -> Value {
        self.server(i).run(&json!({"op":"status"}))["local"].clone()
    }

    fn observe(&mut self, i: usize, expected: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let local = self.status(i);
            if expected(&local) {
                return local;
            }
            assert!(
                Instant::now() < deadline,
                "member {} timed out: {local}",
                IDS[i]
            );
            thread::sleep(Duration::from_millis(75));
        }
    }

    fn joined(&mut self, i: usize, head: &Value) -> Value {
        self.observe(i, |s| {
            s["head"] == *head
                && s["monitor"]["matched"]
                    .as_array()
                    .is_some_and(|peers| peers.len() == 2)
        })
    }

    fn export(&mut self, i: usize) -> WorldSave {
        let out = self.server(i).run(&json!({"op":"export"}));
        let save = WorldSave::read(&serde_json::to_vec(&out["world_save"]).unwrap()).unwrap();
        assert_eq!(save.summary(), out["local"]["world"]);
        save
    }

    fn sync(&mut self, i: usize) -> Value {
        let result = self.server(i).run(&json!({"op":"sync"}));
        assert_eq!(result["ok"], true, "{result}");
        result["local"].clone()
    }
}

impl Drop for Fleet {
    fn drop(&mut self) {
        self.servers = [None, None, None];
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

fn mission(cross: bool) -> WorldJournal {
    let mut mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    let x = if cross {
        mission.spawn[0] = [3, 14];
        mission.spawn[1] = [3, 15];
        3 * METRE - 1
    } else {
        0
    };
    WorldJournal::new(
        Journal::new(mission).unwrap(),
        WorldAnchor::new(Position::new([x, 0, 0]).unwrap()),
        WorldTick((1_u64 << 53) - 1),
    )
    .unwrap()
}

fn propose(status: &Value, change: Value) -> Value {
    json!({"op":"propose","head":status["head"],"change":change})
}

#[test]
fn live_crossing_preserves_real_inputs_and_fences_delayed_requests() {
    let mut world = mission(true);
    let mut group = Fleet::new(&world.save().unwrap());
    let start = group.status(0);
    let gather = Input {
        x: 1,
        z: 0,
        button: Button::Use,
    };
    let east = [gather, gather, Input::default(), Input::default()];
    let events = world.step(east).unwrap();
    assert_eq!(events.actions[0].effect, Effect::Gathered);
    assert_eq!(events.actions[1].effect, Effect::Regrowing);
    let input = propose(&start, json!({"step":east.map(|x| x.code().unwrap())}));
    assert_eq!(group.server(1).run(&input)["message"], "wrong_owner");
    let first = group.server(0).run(&input);
    assert_eq!(first["outcome"], "committed", "{first}");
    assert_eq!(first["notified"], json!(["b", "c"]));
    let moved = group.status(1);
    assert_eq!(moved["owner"], "b");
    assert_eq!(moved["boundary"], 1);
    assert_eq!(group.export(1), world.save().unwrap());
    let back = Input {
        x: -1,
        ..Input::default()
    };
    let west = [back, back, Input::default(), Input::default()];
    world.step(west).unwrap();
    let reverse = propose(&moved, json!({"step":west.map(|x| x.code().unwrap())}));
    assert_eq!(group.server(0).run(&reverse)["message"], "wrong_owner");
    assert_eq!(group.server(1).run(&reverse)["applied"], true);
    let returned = group.status(2);
    assert_eq!(returned["owner"], "c");
    assert_eq!(returned["boundary"], 2);
    assert_ne!(start["writer"], returned["writer"]);
    let retry = group.server(0).run(&input);
    assert_eq!(retry["outcome"], "duplicate");
    assert_eq!(retry["head"], first["head"]);
    assert_eq!(retry["local"]["head"], returned["head"]);
    let other = propose(&start, json!({"step":[4,4,4,4]}));
    assert_eq!(group.server(0).run(&other)["message"], "stale_head");
    for i in 0..3 {
        group.servers[i] = None;
        group.start(i);
        assert_eq!(group.export(i), world.save().unwrap());
    }
}

#[test]
fn an_identical_game_state_does_not_reinstate_an_old_head() {
    let mut group = Fleet::new(&mission(false).save().unwrap());
    let original = group.status(0);
    let delayed = propose(&original, json!({"step":[4,4,4,4]}));
    let b = group.server(1).run(&propose(&original, json!("claim")));
    assert_eq!(b["applied"], true);
    let a = group.server(0).run(&propose(&b["local"], json!("claim")));
    assert_eq!(a["applied"], true);
    let returned = group.status(0);
    for key in ["world", "writer", "owner", "boundary"] {
        assert_eq!(original[key], returned[key]);
    }
    assert_ne!(original["head"], returned["head"]);
    assert_eq!(group.server(0).run(&delayed)["message"], "stale_head");
    assert_eq!(
        group
            .server(0)
            .run(&propose(&returned, json!({"step":[63,4,4,4]})))["message"],
        "invalid_control"
    );
    assert_eq!(group.status(0), returned);
}

#[test]
fn a_different_seed_cannot_vote_and_an_outage_reroutes_the_crossing() {
    let mut group = Fleet::new(&mission(true).save().unwrap());
    let start = group.status(0);
    group.servers[1] = None;
    group.servers[2] = None;
    fs::write(
        group.dir.join("other.json"),
        serde_json::to_vec(&mission(false).save().unwrap()).unwrap(),
    )
    .unwrap();
    let out = group
        .party()
        .args(["bootstrap", "other", "b", GROUP, "other.json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    group.start_from(1, group.ports, "other");
    let east = propose(&start, json!({"step":[14,14,4,4]}));
    let rejected = group.server(0).run(&east);
    assert_eq!(rejected["message"], "no_quorum");
    assert_eq!(group.status(1)["promised"], Value::Null);
    assert_eq!(group.status(0)["head"], start["head"]);
    group.start(2);
    let rerouted = group.server(0).run(&east);
    assert_eq!(rerouted["applied"], true, "{rerouted}");
    assert_eq!(rerouted["notified"], json!(["c"]));
    assert_eq!(group.status(2)["owner"], "c");
    group.servers[1] = None;
    group.start(1);
    assert_eq!(group.sync(1)["head"], rerouted["head"]);
    assert_eq!(group.export(1), group.export(2));
}

#[test]
fn isolated_writer_cannot_advance_or_replace_the_surviving_majority() {
    let mut world = mission(false);
    let mut group = Fleet::new(&world.save().unwrap());
    let start = group.status(0);
    group.servers[0] = None;
    let mut routes = group.ports;
    routes.swap(1, 2);
    // Both routes lead to live but wrong endpoints. A cannot vote twice,
    // and its claim to be the original owner cannot substitute for a quorum.
    group.start_at(0, routes);
    let stale = propose(&start, json!({"advance":1}));
    assert_eq!(group.server(0).run(&stale)["message"], "no_quorum");
    assert_eq!(group.export(0), world.save().unwrap());
    let claim = propose(&start, json!("claim"));
    let moved = group.server(1).run(&claim);
    assert_eq!(moved["applied"], true, "{moved}");
    assert_eq!(moved["local"]["owner"], "b");
    assert_eq!(moved["local"]["boundary"], 0);
    assert_ne!(moved["head"], start["head"]);
    assert_eq!(group.export(1), world.save().unwrap());
    assert_eq!(group.status(0)["head"], start["head"]);
    group.servers[0] = None;
    let next = propose(&moved["local"], json!({"advance":2}));
    let progress = group.server(1).run(&next);
    assert_eq!(progress["applied"], true, "{progress}");
    for _ in 0..2 {
        world.step(world.game().scripted()).unwrap();
    }
    group.start(0);
    assert_eq!(group.sync(0)["head"], progress["head"]);
    assert_eq!(group.server(0).run(&stale)["message"], "stale_head");
    assert_eq!(group.export(0), world.save().unwrap());
    let restore = propose(&progress["local"], json!("claim"));
    assert_eq!(group.server(0).run(&restore)["applied"], true);
    assert_eq!(group.status(0)["owner"], "a");
    assert_eq!(group.server(0).run(&stale)["message"], "stale_head");
    for i in 0..3 {
        assert_eq!(group.export(i), world.save().unwrap());
    }
}

#[test]
fn three_servers_replay_every_seam_and_the_paused_valley() {
    let mut world = WorldJournal::new(
        Journal::new(Mission::read(SAMPLE.as_bytes()).unwrap()).unwrap(),
        WorldAnchor::new(
            Position::from_parts([-2_000_000_000, 0, 2_000_000_000], [262143, 0, 1]).unwrap(),
        ),
        WorldTick((1_u64 << 53) - 2),
    )
    .unwrap();
    let mut group = Fleet::new(&world.save().unwrap());
    let mut owner = 0;
    let mut boundaries = vec![];
    let mut head = group.status(owner);
    while !world.game().finished() {
        let request = propose(&head, json!({"advance":3518}));
        let result = group.server(owner).run(&request);
        assert_eq!(result["outcome"], "committed", "{result}");
        let next = &result["local"];
        let end = next["boundary"].as_u64().unwrap() as u32;
        assert!(end > world.game().state().tick && end <= 3518);
        while world.game().state().tick < end {
            world.step(world.game().scripted()).unwrap();
        }
        let expected = world.save().unwrap();
        let handoff = expected.handoff(end).unwrap();
        if handoff.transfer.is_some() {
            owner = (owner + 1) % 3;
            boundaries.push(end);
        }
        head = group.status(owner);
        assert_eq!(head["owner"], IDS[owner]);
        assert_eq!(head["writer"], handoff.after.writer);
        assert_eq!(head["head"], result["head"]);
        assert_eq!(group.export(owner), expected);
    }
    assert_eq!(boundaries, [113, 416, 710, 901, 3252, 3417]);
    for i in 0..3 {
        assert_eq!(group.export(i), world.save().unwrap());
        drop(group.server(i).process.stdin.take());
        let closed = group.server(i).read();
        assert_eq!(closed["local"]["boundary"], 3518);
        assert!(group.server(i).process.wait().unwrap().success());
    }
}

#[test]

fn concurrent_claims_never_confirm_two_owners_for_one_parent() {
    let mut group = Fleet::new(&mission(false).save().unwrap());
    let start = group.status(0);
    let claim = propose(&start, json!("claim"));
    group.server(1).send(&claim);
    group.server(2).send(&claim);
    let replies = [group.server(1).read(), group.server(2).read()];
    let applied = replies.iter().filter(|r| r["applied"] == true).count();
    assert!(applied <= 1, "{replies:?}");
    // A race may interrupt both proposers. A stable proposer must recover
    // any already accepted entry before its own request can succeed.
    for _ in 0..3 {
        if group.sync(1)["slots"] == 1 {
            break;
        }
        group.server(1).run(&claim);
    }
    let chosen = group.sync(0);
    assert_eq!(chosen["slots"], 1, "{replies:?}");
    for reply in &replies {
        if reply["ok"] == true {
            assert_eq!(reply["head"], chosen["head"]);
        }
    }
    for i in 1..3 {
        assert_eq!(group.sync(i)["head"], chosen["head"]);
    }
}

#[test]
fn a_returning_owner_replays_then_votes_on_a_real_crossing() {
    let mut world = mission(true);
    let mut fleet = Fleet::launch(&world.save().unwrap(), true);
    let start = fleet.status(0);
    fleet.joined(0, &start["head"]);
    let stale = propose(&start, json!({"step":[14,14,4,4]}));
    fleet.servers[0] = None;
    // Only observe. No supervisor sends a claim, sync or game input.
    let moved = fleet.observe(1, |s| s["owner"] == "b");
    assert_eq!(moved["slots"], 1);
    assert_eq!(moved["writer"], start["writer"]);
    assert_eq!(moved["world"], start["world"]);
    assert_ne!(moved["head"], start["head"]);
    fleet.observe(2, |s| s["head"] == moved["head"]);
    let idle = propose(&moved, json!({"step":[4,4,4,4]}));
    let next = fleet.server(1).run(&idle);
    assert_eq!(next["outcome"], "committed", "{next}");
    world.step([Input::default(); 4]).unwrap();

    fleet.start(0);
    let back = fleet.joined(0, &next["head"]);
    assert_eq!(back["owner"], "b");
    assert_eq!(back["slots"], 2);
    assert_eq!(fleet.export(0), world.save().unwrap());
    assert_eq!(fleet.server(0).run(&stale)["message"], "stale_head");

    // B needs the returning A as both its witness and its destination.
    fleet.servers[2] = None;
    let crossing = propose(&back, stale["change"].clone());
    let progress = fleet.server(1).run(&crossing);
    assert_eq!(progress["applied"], true, "{progress}");
    assert_eq!(progress["chosen"]["witness"], "a");
    assert_eq!(progress["local"]["owner"], "a");
    assert_eq!(progress["local"]["slots"], 3);
    let gather = Input {
        x: 1,
        z: 0,
        button: Button::Use,
    };
    world
        .step([gather, gather, Input::default(), Input::default()])
        .unwrap();
    assert_eq!(fleet.server(0).run(&stale)["message"], "stale_head");
    fleet.start(2);
    for i in 0..3 {
        let current = fleet.joined(i, &progress["head"]);
        assert_eq!(current["slots"], 3);
        assert_eq!(fleet.export(i), world.save().unwrap());
    }
    drop(fleet.server(2).process.stdin.take());
    assert_eq!(fleet.server(2).read()["ok"], true);
    assert!(fleet.server(2).process.wait().unwrap().success());
}

#[test]
fn automatic_recovery_requires_a_pair_and_survives_successive_losses() {
    let seed = mission(false).save().unwrap();
    let mut fleet = Fleet::launch(&seed, true);
    let start = fleet.status(0);
    fleet.servers[0] = None;
    fleet.servers[2] = None;
    let isolated = fleet.observe(1, |s| s["monitor"]["suspect"] == true);
    assert_eq!(isolated["head"], start["head"]);
    assert_eq!(isolated["promised"], Value::Null);
    assert_eq!(isolated["monitor"]["matched"], json!([]));
    let mut previous = start;
    for (slot, owner, returning) in [(1, 1, 2), (2, 2, 0), (3, 0, 1)] {
        fleet.start(returning);
        let elected = fleet.observe(owner, |s| s["slots"] == slot);
        assert_eq!(elected["owner"], IDS[owner]);
        assert_ne!(elected["head"], previous["head"]);
        let witness = fleet.observe(returning, |s| s["head"] == elected["head"]);
        assert_eq!(witness["owner"], IDS[owner]);
        assert_eq!(fleet.export(returning), seed);
        assert_eq!(fleet.export(owner), seed);
        previous = elected;
        fleet.servers[owner] = None;
    }
}

#[test]
fn one_sided_suspicion_is_insufficient_but_two_broken_return_routes_trigger_takeover() {
    let seed = mission(false).save().unwrap();
    let mut fleet = Fleet::launch(&seed, true);
    let start = fleet.status(0);
    fleet.joined(0, &start["head"]);
    fleet.servers[0] = None;
    // A can respond to B's probes but cannot reach B to run a vote.
    // A and C still have a working pair. B is the designated successor.
    let silent = listener();
    let mut routes = fleet.ports;
    routes[1] = silent.local_addr().unwrap().port();
    fleet.start_at(0, routes);
    fleet.observe(1, |s| {
        s["monitor"]["owner_misses"].as_u64().unwrap_or_default() >= 6
    });
    assert_eq!(fleet.status(1)["promised"], Value::Null);
    assert_eq!(fleet.status(2)["monitor"]["suspect"], false);
    assert_eq!(fleet.status(2)["head"], start["head"]);

    // Now both return routes lead to live but incorrect endpoints.
    fleet.servers[0] = None;
    routes = fleet.ports;
    routes.swap(1, 2);
    fleet.start_at(0, routes);
    let moved = fleet.observe(1, |s| s["owner"] == "b");
    assert_eq!(moved["slots"], 1);
    fleet.observe(2, |s| s["head"] == moved["head"]);
    assert_eq!(fleet.status(0)["head"], start["head"]);
    let late = propose(&start, json!({"advance":1}));
    assert_eq!(fleet.server(0).run(&late)["message"], "no_quorum");
    fleet.servers[0] = None;
    fleet.start(0);
    let restored = fleet.joined(0, &moved["head"]);
    assert_eq!(restored["owner"], "b");
    assert_eq!(fleet.server(0).run(&late)["message"], "stale_head");
    assert_eq!(fleet.export(0), seed);
}
