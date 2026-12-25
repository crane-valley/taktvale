use super::*;
use std::{io::Read, net::TcpStream};
use taktvale_action::frontier::world::handoff::quorum::RegionClient;

#[cfg(feature = "region-tls")]
#[path = "players.rs"]
mod region_tls_players;

#[derive(PartialEq)]
enum Profile {
    Plain,
    Controllers,
    Players,
}

fn launch(command: &mut Command) -> (Server, Value) {
    let mut process = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = BufReader::new(process.stdout.take().unwrap());
    let mut server = Server { process, output };
    let ready = server.read();
    assert_eq!(ready["op"], "ready", "{ready}");
    (server, ready)
}

struct Watch(Server);

impl Watch {
    fn wait(&mut self, phase: &str, generation: u64) -> Value {
        let end = Instant::now() + Duration::from_secs(22);
        loop {
            let response = self.0.run(&json!({"op":"status"}));
            let voter = &response["voter"];
            if voter["phase"] == phase && voter["generation"] == generation {
                return voter.clone();
            }
            assert!(Instant::now() < end, "{response}");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        drop(self.0.process.stdin.take());
        let _ = self.0.process.wait();
    }
}

// The watch closes before its fixture releases the voter directory.
struct Group {
    watch: Option<Watch>,
    fleet: Fleet,
    ports: [u16; 3],
    cluster: String,
}

impl Group {
    fn new(seed: &WorldSave, restart_ms: Option<u64>) -> Self {
        Self::start(seed, restart_ms, None).0
    }

    fn start(
        seed: &WorldSave,
        restart_ms: Option<u64>,
        silent: Option<usize>,
    ) -> (Self, Vec<TcpListener>) {
        Self::with_transport(seed, restart_ms, silent, Profile::Plain)
    }

    fn with_transport(
        seed: &WorldSave,
        restart_ms: Option<u64>,
        silent: Option<usize>,
        profile: Profile,
    ) -> (Self, Vec<TcpListener>) {
        Self::with_trust(seed, restart_ms, silent, profile, false)
    }

    fn with_trust(
        seed: &WorldSave,
        restart_ms: Option<u64>,
        silent: Option<usize>,
        profile: Profile,
        managed: bool,
    ) -> (Self, Vec<TcpListener>) {
        let mut held = vec![];
        let (mut fleet, peers, cluster) = Fleet::bootstrap(seed, true);
        if profile != Profile::Plain {
            let mut issue = fleet.party();
            issue.args(["provision", "identities", &cluster]);
            if profile == Profile::Players {
                issue.arg("--players");
            }
            let result = issue.output().unwrap();
            assert!(result.status.success(), "{result:?}");
            let issued: Value = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(issued["transport"], "mtls-1.3");
            assert_eq!(issued["cluster"], cluster);
            if profile == Profile::Players {
                assert_eq!(
                    issued["players"],
                    json!(["player-1", "player-2", "player-3", "player-4"])
                );
                assert_eq!(issued["steward"], "steward");
                assert!(!fleet.dir.join("identities/client-1").exists());
            } else {
                assert_eq!(issued["clients"], json!(["client-1", "client-2"]));
            }
            fleet.tls = true;
            if managed {
                let trust = fleet
                    .party()
                    .args(["trust", "trust", &cluster, "identities/a"])
                    .output()
                    .unwrap();
                assert!(trust.status.success(), "{trust:?}");
                fleet.managed = true;
            }
        }
        let clients = listeners();
        let ports = clients.each_ref().map(|l| l.local_addr().unwrap().port());
        let mut watch = None;
        for (i, (peer, client)) in peers.into_iter().zip(clients).enumerate() {
            if Some(i) == silent {
                held.extend([peer, client]);
                continue;
            }
            let supervise = i == 0 && restart_ms.is_some();
            let mut command = fleet.party();
            let mode = if supervise { "watch" } else { "serve" };
            command
                .args([mode, IDS[i], IDS[i], GROUP])
                .args(fleet.ports.map(|p| p.to_string()));
            if !supervise {
                command.args(["--auto-failover", "--client-port"]);
            }
            command.arg(ports[i].to_string()).arg(&cluster);
            if supervise {
                command
                    .arg("--restart-ms")
                    .arg(restart_ms.unwrap().to_string());
            }
            command.args(fleet.identity(IDS[i]));
            drop((peer, client));
            let (server, ready) = launch(&mut command);
            if supervise {
                assert_eq!(ready["voter"]["generation"], 1);
                watch = Some(Watch(server));
            } else {
                assert_eq!(ready["local"]["cluster"], cluster);
                fleet.servers[i] = Some(server);
            }
        }
        (
            Self {
                watch,
                fleet,
                ports,
                cluster,
            },
            held,
        )
    }

    fn client(&self) -> (Server, Value) {
        self.client_as("client-1")
    }

    fn client_as(&self, identity: &str) -> (Server, Value) {
        launch(
            self.fleet
                .party()
                .args(["client", &self.cluster])
                .args(self.ports.map(|p| p.to_string()))
                .args(self.fleet.identity(identity)),
        )
    }
}

#[cfg(not(feature = "region-tls"))]
#[test]
fn a_binary_without_region_tls_never_opens_a_requested_secure_route() {
    let (fleet, _reserved, cluster) = Fleet::bootstrap(&mission(false).save().unwrap(), false);
    let mut launch = fleet.party();
    launch
        .args(["serve", "a", "a", GROUP])
        .args(fleet.ports.map(|p| p.to_string()))
        .args(["--tls", "missing"]);
    for result in [
        launch.output().unwrap(),
        fleet
            .party()
            .args(["provision", "missing", &cluster])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["provision", "missing", &cluster, "--players"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-keys", "missing", "trust", "2"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-keys", "missing", "trust", "2", "--redundant"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-keys", "missing", "trust", "2", "--managed"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-manager", "missing", "1", "2", "3", "manager-1"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-admin", "missing", "1", "2", "3", "inspect"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args([
                "trust-bridge",
                "missing",
                "1",
                "2",
                "3",
                "forwarder-1",
                "4",
                "5",
                "6",
            ])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-follow", "missing", "1", "2", "3", "host-1"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-replicate", "missing", "1", "2", "3", "forwarder-1"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-publish", "missing", "0", "publisher"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["trust-follow", "missing", "1", "host-1"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["renew", "missing", &cluster, "player-1", "trusted"])
            .output()
            .unwrap(),
        fleet
            .party()
            .args(["client", &cluster, "1", "2", "3", "--tls", "missing"])
            .output()
            .unwrap(),
    ] {
        assert!(!result.status.success());
        assert!(format!("{result:?}").contains("region_tls_not_built"));
    }
    assert!(!fleet.dir.join("missing").exists());
}

#[test]
fn silent_peer_cannot_block_two_live_voters_and_their_client() {
    // TCP connects to B succeed but neither its vote nor its client
    // listener answers. The coordinator normally tries B before C.
    let (mut group, _listeners) = Group::start(&mission(true).save().unwrap(), None, Some(1));
    let (mut client, ready) = group.client();
    let first = client.run(&propose(&ready["local"], json!({"step":[4,4,4,4]})));
    assert_eq!(first["applied"], true, "{first}");
    assert_eq!(first["chosen"]["witness"], "c");
    let next = client.run(&propose(&first["local"], json!({"step":[14,14,4,4]})));
    assert_eq!(next["applied"], true, "{next}");
    let saved = client.run(&json!({"op":"export"}));
    assert_eq!(saved["route"]["member"], "c");
    assert_eq!(saved["local"]["slots"], 2);
    assert_eq!(saved["local"]["boundary"], 2);
    assert_eq!(saved["world_save"], json!(group.fleet.export(0)));
    assert_eq!(saved["world_save"], json!(group.fleet.export(2)));
}

#[test]
fn stopped_writer_restarts_and_the_same_client_crosses_back_to_it() {
    restart_and_cross(false);
}

#[cfg(feature = "region-tls")]
#[test]
fn region_tls_protects_the_same_client_across_failover_and_restart() {
    restart_and_cross(true);
}

fn restart_and_cross(authenticated: bool) {
    let mut world = mission(true);
    let profile = if authenticated {
        Profile::Controllers
    } else {
        Profile::Plain
    };
    let mut group = Group::with_transport(&world.save().unwrap(), Some(4500), None, profile).0;
    let (mut client, ready) = group.client();
    let expected = if authenticated {
        "mtls-1.3"
    } else {
        "plaintext-loopback"
    };
    assert_eq!(ready["route"]["transport"], expected);
    assert_eq!(ready["local"]["transport"], expected);
    assert_eq!(ready["route"]["member"], "a");
    let watch = group.watch.as_mut().unwrap();
    let invalid = watch.0.run(&json!({"op":"claim"}));
    assert_eq!(invalid["message"], "invalid_command");
    assert_eq!(
        watch.wait("running", 1)["observed"]["head"],
        ready["local"]["head"]
    );
    let first = propose(&ready["local"], json!({"step":[4,4,4,4]}));

    // A cannot publish even its next promise. Only the private heartbeat
    // and the other voters can drive recovery while this input is in flight.
    let blocker = group.fleet.dir.join("a/staging.tmp");
    fs::create_dir(&blocker).unwrap();
    client.send(&first);
    assert_eq!(watch.wait("backoff", 1)["attempt"], 1);
    fs::remove_dir(blocker).unwrap();
    let committed = client.read();
    assert_eq!(committed["outcome"], "committed", "{committed}");
    assert_eq!(committed["route"]["member"], "b");
    assert_eq!(committed["route"]["switches"], 1);
    assert_eq!(committed["local"]["slots"], 2);
    world.step([Input::default(); 4]).unwrap();
    assert_eq!(group.fleet.export(1), world.save().unwrap());
    let restarted = watch.wait("running", 2);
    assert_eq!(restarted["observed"]["transport"], expected);
    assert!(restarted["observed"]["rejoin"]["remaining"].is_u64());

    // The restarted A is now the only possible witness and destination.
    group.fleet.servers[2] = None;
    let crossing = propose(&committed["local"], json!({"step":[14,14,4,4]}));
    let crossed = client.run(&crossing);
    assert_eq!(crossed["applied"], true, "{crossed}");
    assert_eq!(crossed["chosen"]["witness"], "a");
    let use_east = Input {
        x: 1,
        z: 0,
        button: Button::Use,
    };
    world
        .step([use_east, use_east, Input::default(), Input::default()])
        .unwrap();
    let exported = client.run(&json!({"op":"export"}));
    assert_eq!(exported["route"]["member"], "a");
    assert_eq!(exported["route"]["switches"], 2);
    assert_eq!(exported["world_save"], json!(world.save().unwrap()));
    let (mut fresh, _) = group.client_as("client-2");
    let duplicate = fresh.run(&first);
    assert_eq!(duplicate["outcome"], "duplicate");
    assert_eq!(duplicate["head"], committed["head"]);
    assert_eq!(duplicate["local"]["slots"], 3);
    let stale = propose(&ready["local"], json!({"advance":5}));
    assert_eq!(fresh.run(&stale)["message"], "stale_head");
    assert_eq!(fresh.run(&crossing)["outcome"], "duplicate");
    assert_eq!(group.fleet.status(1)["slots"], 3);

    // An intentional stop must release the directory and must not respawn.
    drop(group.watch.take());
    if authenticated {
        let plaintext = group
            .fleet
            .party()
            .args(["serve", "a", "a", GROUP])
            .args(group.fleet.ports.map(|p| p.to_string()))
            .output()
            .unwrap();
        assert!(!plaintext.status.success(), "{plaintext:?}");
        assert!(format!("{plaintext:?}").contains("region_tls_required"));
    }
    group.fleet.start(0);
    assert_eq!(group.fleet.export(0), world.save().unwrap());
}

#[test]
fn a_missing_voter_stops_retries_without_bootstrapping_a_new_identity() {
    let mut group = Group::new(&mission(false).save().unwrap(), Some(250));
    let (mut client, ready) = group.client();
    let root = group.fleet.dir.join("a");
    fs::create_dir(root.join("staging.tmp")).unwrap();
    let file = root.join("voter.json");
    let original = fs::read(&file).unwrap();
    let removed = root.join("unavailable.json");
    fs::rename(&file, &removed).unwrap();
    client.send(&propose(&ready["local"], json!({"step":[4,4,4,4]})));
    let watch = group.watch.as_mut().unwrap();
    let stopped = watch.wait("halted", 1);
    assert_eq!(stopped["message"], "restart_limit");
    assert!(stopped.get("pid").is_none());
    let receipt = client.read();
    assert_eq!(receipt["applied"], true, "{receipt}");
    assert_eq!(receipt["route"]["member"], "b");
    assert!(!file.exists());
    assert_eq!(fs::read(removed).unwrap(), original);
}

fn read_frame(stream: &mut TcpStream) -> Vec<u8> {
    // Winsock can carry the listener's nonblocking mode into an accepted stream.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    let mut len = [0; 4];
    stream.read_exact(&mut len).unwrap();
    let n = u32::from_le_bytes(len) as usize;
    assert!(n < 1 << 20);
    let mut data = vec![0; n + 4];
    data[..4].copy_from_slice(&len);
    stream.read_exact(&mut data[4..]).unwrap();
    data
}

#[test]
fn losing_the_reply_after_a_crossing_retries_on_the_new_owner() {
    let mut group = Group::new(&mission(true).save().unwrap(), None);
    let proxy = listener();
    let dest = group.ports[0];
    let mut routes = group.ports;
    routes[0] = proxy.local_addr().unwrap().port();
    let mut client = RegionClient::new(&group.cluster, routes).unwrap();
    let input = propose(&group.fleet.status(0), json!({"step":[14,14,4,4]}));
    let bytes = serde_json::to_vec(&input).unwrap();
    let receipt = thread::scope(|scope| {
        let submitted = scope.spawn(move || client.request(&bytes));
        // Forward discovery and the real request. Keep the second socket
        // open but withhold its successful reply until the retry finishes.
        proxy.set_nonblocking(true).unwrap();
        let end = Instant::now() + Duration::from_secs(15);
        let exchange = || {
            let mut source = loop {
                match proxy.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < end);
                        thread::sleep(Duration::from_millis(3));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            let mut server = TcpStream::connect(("127.0.0.1", dest)).unwrap();
            server.write_all(&read_frame(&mut source)).unwrap();
            (source, read_frame(&mut server))
        };
        let (mut discovery, response) = exchange();
        discovery.write_all(&response).unwrap();
        let (lost, response) = exchange();
        let reply: Value = serde_json::from_slice(&response[4..]).unwrap();
        assert_eq!(reply["body"]["Done"]["outcome"], "committed");
        drop(proxy);
        let receipt = submitted.join().unwrap().unwrap();
        drop(lost);
        assert_eq!(receipt["head"], reply["body"]["Done"]["head"]);
        receipt
    });
    assert_eq!(receipt["route"]["member"], "b");
    assert_eq!(receipt["route"]["attempts"], 2);
    assert_eq!(receipt["outcome"], "duplicate");
    for i in 0..3 {
        let local = group.fleet.status(i);
        assert_eq!(local["slots"], 1);
        assert_eq!(local["boundary"], 1);
        assert_eq!(local["head"], receipt["head"]);
    }
}

#[test]
fn conflicting_clients_cannot_skip_an_input_after_two_owner_changes() {
    let mut group = Group::new(&mission(false).save().unwrap(), None);
    let (mut left, ready) = group.client();
    let (mut right, _) = group.client();
    let start = &ready["local"];
    let b = group.fleet.server(1).run(&propose(start, json!("claim")));
    assert_eq!(b["applied"], true, "{b}");
    let c = group
        .fleet
        .server(2)
        .run(&propose(&b["local"], json!("claim")));
    assert_eq!(c["applied"], true, "{c}");

    // Both clients still hold the original head. Either one can win.
    let first = propose(start, json!({"step":[4,4,4,4]}));
    let second = propose(start, json!({"step":[14,14,4,4]}));
    left.send(&first);
    right.send(&second);
    let a = left.read();
    let b = right.read();
    let (committed, rejected, winner, loser) = if a["ok"] == true {
        (a, b, first, second)
    } else {
        (b, a, second, first)
    };
    assert_eq!(committed["outcome"], "committed", "{committed}");
    assert_eq!(
        committed["chosen"]["vote"]["entry"]["change"],
        winner["change"]
    );
    assert_eq!(committed["route"]["member"], "c");
    assert_eq!(rejected["message"], "stale_head", "{rejected}");
    for client in [&mut left, &mut right] {
        let prior = client.run(&winner);
        assert_eq!(prior["outcome"], "duplicate");
        assert_eq!(prior["head"], committed["head"]);
        assert_eq!(client.run(&loser)["message"], "stale_head");
    }
    for i in 0..3 {
        let status = group.fleet.status(i);
        assert_eq!(status["head"], committed["head"]);
        assert_eq!(status["slots"], 3);
        assert_eq!(status["boundary"], 1);
    }
}

#[test]
fn client_ports_are_pinned_and_cannot_claim_ownership() {
    let mut group = Group::new(&mission(false).save().unwrap(), None);
    let original = group.fleet.status(0);
    let head = original["head"].clone();
    let command = json!({"op":"propose","head":head,"change":{"step":[4,4,4,4]}});
    let frame = json!({"version":1,"cluster":group.cluster,"build":env!("ACTION_SOURCE"),
        "member":"a","body":{"Execute":{"at":head,"request":command}}});
    for (field, value) in [
        ("version", json!(2)),
        ("cluster", json!("unrelated")),
        ("build", json!("other")),
        ("member", json!("b")),
    ] {
        let mut incorrect = frame.clone();
        incorrect[field] = value;
        let raw = serde_json::to_vec(&incorrect).unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", group.ports[0])).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.write_all(&(raw.len() as u32).to_le_bytes()).unwrap();
        s.write_all(&raw).unwrap();
        assert_eq!(s.read(&mut [0; 1]).unwrap(), 0);
    }
    let (mut client, _) = group.client();
    let claim = propose(&original, json!("claim"));
    assert_eq!(client.run(&claim)["message"], "invalid_proposal");
    assert_eq!(
        client.run(&json!({"op":"sync"}))["message"],
        "invalid_command"
    );
    for request in [
        json!({"op":"roster","head":head,"grants":[{"role":"disabled"},{"role":"disabled"},{"role":"disabled"},{"role":"disabled"}]}),
        json!({"op":"input","head":head,"seat":0,"code":4}),
    ] {
        assert_eq!(client.run(&request)["message"], "access_denied");
    }
    let fresh = group.fleet.status(0);
    assert_eq!(fresh["head"], head);
    assert!(fresh["promised"].is_null());
    assert!(RegionClient::new(&group.cluster, [group.ports[0]; 3]).is_err());
    assert!(RegionClient::new("wrong", group.ports).is_err());
}
