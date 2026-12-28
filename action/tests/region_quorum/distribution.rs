//! The publisher, both mirrors, clients and all voters use distinct processes.
use super::*;

#[path = "redundancy.rs"]
mod redundancy;

fn command(group: &Group, args: &[&str], ok: bool) -> Value {
    let result = group.fleet.party().args(args).output().unwrap();
    let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(result.status.success(), ok, "{reply}");
    assert_eq!(reply["ok"], ok, "{reply}");
    reply
}

fn publisher(group: &Group, port: u16, keys: &str) -> Server {
    let (server, ready) =
        launch(
            group
                .fleet
                .party()
                .args(["trust-publish", "trust", &port.to_string(), keys]),
        );
    assert_eq!(ready["local"]["transport"], "mtls-1.3");
    assert_eq!(ready["local"]["port"], port);
    server
}

fn follow(group: &Group, port: u16, host: u8) -> Server {
    let (server, ready) = launch(group.fleet.party().args([
        "trust-follow",
        &format!("feed/mirror-{host}"),
        &port.to_string(),
        &format!("feed/host-{host}"),
        "--poll-ms",
        "300",
    ]));
    assert_eq!(ready["local"]["host"], host);
    server
}

fn stop(mut service: Server) {
    drop(service.process.stdin.take());
    let result = service.read();
    assert_eq!(result["ok"], true, "{result}");
    assert!(service.process.wait().unwrap().success());
}

fn wait(server: &mut Server, accept: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = server.run(&json!({"op":"status"}));
        let local = &status["local"];
        if accept(local) {
            return local.clone();
        }
        assert!(Instant::now() < end, "{status}");
        thread::sleep(Duration::from_millis(90));
    }
}

fn caught_up(publisher: &mut Server, followers: &mut [Server; 2], wanted: &Value) {
    for host in followers {
        let state = wait(host, |v| {
            v["fresh"] == true && v["state"] == "current" && v["revision"] == wanted["revision"]
        });
        assert_eq!(state["digest"], wanted["digest"]);
    }
    let published = wait(publisher, |v| v["reported_current"] == json!([1, 2]));
    assert_eq!(published["digest"], wanted["digest"]);
}

fn setup() -> (Group, [TcpListener; 3], [TcpListener; 3]) {
    let (fleet, peers, cluster) = Fleet::bootstrap(&mission(false).save().unwrap(), true);
    let clients = listeners();
    let group = Group {
        watch: None,
        fleet,
        cluster,
        ports: clients.each_ref().map(|l| l.local_addr().unwrap().port()),
    };
    command(
        &group,
        &["provision", "identities", &group.cluster, "--players"],
        true,
    );
    command(
        &group,
        &["trust", "trust", &group.cluster, "identities/a"],
        true,
    );
    (group, peers, clients)
}

fn start_regions(group: &mut Group, peers: [TcpListener; 3], clients: [TcpListener; 3]) {
    start_regions_on(group, peers, clients, [1, 1, 2]);
}

fn start_regions_on(
    group: &mut Group,
    peers: [TcpListener; 3],
    clients: [TcpListener; 3],
    hosts: [u8; 3],
) {
    run_regions(group, peers, clients, hosts, None);
}

fn run_regions(
    group: &mut Group,
    peers: [TcpListener; 3],
    clients: [TcpListener; 3],
    hosts: [u8; 3],
    restart_owner_ms: Option<u64>,
) {
    for (i, (peer, client)) in peers.into_iter().zip(clients).enumerate() {
        let label = IDS[i];
        let mirror = format!("feed/mirror-{}", hosts[i]);
        let mut command = group.fleet.party();
        let restart = restart_owner_ms.filter(|_| i == 0);
        let mode = if restart.is_some() { "watch" } else { "serve" };
        command
            .args([mode, label, label, GROUP])
            .args(group.fleet.ports.map(|p| p.to_string()));
        if restart.is_none() {
            command.args(["--auto-failover", "--client-port"]);
        }
        command.arg(group.ports[i].to_string()).arg(&group.cluster);
        if let Some(ms) = restart {
            command.arg("--restart-ms").arg(ms.to_string());
        }
        command.args(["--tls", &format!("identities/{label}"), "--voters", &mirror]);
        drop((peer, client));
        let (voter, ready) = launch(&mut command);
        if restart.is_some() {
            assert_eq!(ready["voter"]["observed"]["voter_trust"]["loaded"], true);
            group.watch = Some(Watch(voter));
        } else {
            assert_eq!(ready["local"]["voter_trust"]["loaded"], true);
            group.fleet.servers[i] = Some(voter);
        }
    }
}

fn client(group: &Group, name: &str, host: u8) -> (Server, Value) {
    launch(
        group
            .fleet
            .party()
            .args(["client", &group.cluster])
            .args(group.ports.map(|p| p.to_string()))
            .args([
                "--tls",
                &format!("identities/{name}"),
                "--voters",
                &format!("feed/mirror-{host}"),
            ]),
    )
}

#[test]
fn two_hosts_follow_the_operator_through_withdrawal_replacement_and_a_missed_revision() {
    let mut world = mission(false);
    let (mut group, peers, clients) = setup();
    let feed = command(&group, &["trust-keys", "feed", "trust", "2"], true);
    let reserved = listener();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let mut source = publisher(&group, port, "feed/publisher");
    let mut hosts = [follow(&group, port, 1), follow(&group, port, 2)];
    caught_up(&mut source, &mut hosts, &feed);
    assert_eq!(
        source.run(&json!({"op":"voter","revision":0,"member":"a"}))["ok"],
        false
    );
    assert_eq!(hosts[0].run(&json!({"op":"advance"}))["ok"], false);
    start_regions(&mut group, peers, clients);
    let (mut steward, ready) = client(&group, "steward", 1);
    let grant = steward.run(&assign(
        &ready["local"]["head"],
        [player(0), idle(), idle(), idle()],
    ));
    assert_eq!(grant["applied"], true, "{grant}");
    let (mut player, _) = client(&group, "player-1", 2);
    let owner = report(&group, "a", 1);
    let renewed = change(&group, &["0", "a", "1", &owner], true);
    caught_up(&mut source, &mut hosts, &renewed);
    let status = player.run(&json!({"op":"status"}));
    assert_eq!(status["local"]["head"], grant["head"], "{status}");
    assert_eq!(status["route"]["voter_trust"]["digest"], renewed["digest"]);
    let withdrawn = change(&group, &["1", "c", "revoke"], true);
    caught_up(&mut source, &mut hosts, &withdrawn);
    assert_eq!(
        group.fleet.server(2).run(&json!({"op":"sync"}))["ok"],
        false
    );
    let first = player.run(&input(&grant["head"], 0, 4));
    assert_eq!(first["applied"], true, "{first}");
    world.step([Input::unpack(4).unwrap(); 4]).unwrap();
    assert_eq!(group.fleet.status(2)["head"], grant["head"]);

    stop(source);
    for host in &mut hosts {
        let state = wait(host, |v| v["state"] == "unreachable");
        assert_eq!(state["revision"], 2);
    }
    let returning = report(&group, "c", 1);
    change(&group, &["2", "c", "1", &returning], true);
    let another = report(&group, "b", 1);
    let restored = change(&group, &["3", "b", "1", &another], true);
    let mut source = publisher(&group, port, "feed/publisher");
    caught_up(&mut source, &mut hosts, &restored);
    for host in &mut hosts {
        let state = host.run(&json!({"op":"status"}));
        assert_eq!(state["local"]["updates"], 3, "{state}");
    }
    assert_eq!(
        group.fleet.joined(2, &first["head"])["voter_trust"]["digest"],
        restored["digest"]
    );
    assert_eq!(group.fleet.export(2), world.save().unwrap());
    let second = player.run(&input(&first["head"], 0, 4));
    assert_eq!(second["applied"], true, "{second}");
    world.step([Input::unpack(4).unwrap(); 4]).unwrap();
    let exported = steward.run(&json!({"op":"export"}));
    assert_eq!(
        exported["route"]["voter_trust"]["digest"],
        restored["digest"]
    );
    assert_eq!(exported["world_save"], json!(world.save().unwrap()));

    // A refusal invalidates every receipt immediately. Local inability
    // to authenticate must reset the monitor before the next campaign.
    for i in 0..3 {
        group.fleet.joined(i, &second["head"]);
    }
    let path = group.fleet.dir.join("trust/voters.json");
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"unavailable").unwrap();
    for host in &mut hosts {
        wait(host, |r| r["state"] == "rejected" && r["fresh"] == false);
    }
    for i in 0..3 {
        let paused = group.fleet.observe(i, |r| {
            r["monitor"].is_null() && r["voter_trust"]["loaded"] == false
        });
        assert_eq!(paused["head"], second["head"]);
    }
    fs::write(&path, original).unwrap();
    caught_up(&mut source, &mut hosts, &restored);
    for i in 0..3 {
        group.fleet.joined(i, &second["head"]);
    }
    assert_eq!(
        steward.run(&json!({"op":"export"}))["world_save"],
        exported["world_save"]
    );
    for service in hosts {
        stop(service);
    }
    stop(source);
}

#[test]
fn a_restarted_follower_rejects_a_different_authority_and_an_older_source() {
    let (group, _peers, _clients) = setup();
    let old = fs::read(group.fleet.dir.join("trust/voters.json")).unwrap();
    command(&group, &["trust-keys", "feed", "trust", "1"], true);
    command(&group, &["trust-keys", "other", "trust", "1"], true);
    let reserved = listener();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    for (route, delay) in [(0, 250), (port, 249), (port, 5001)] {
        let error = command(
            &group,
            &[
                "trust-follow",
                "feed/mirror-1",
                &route.to_string(),
                "feed/host-1",
                "--poll-ms",
                &delay.to_string(),
            ],
            false,
        );
        assert_eq!(error["message"], "invalid_distribution_route");
    }
    let foreign = publisher(&group, port, "other/publisher");
    let mut host = follow(&group, port, 1);
    let first = wait(&mut host, |r| r["state"] == "unreachable");
    assert_eq!(first["fresh"], false);
    assert!(
        !group
            .fleet
            .dir
            .join("feed/mirror-1/confirmation.json")
            .exists()
    );
    stop(foreign);
    let correct = publisher(&group, port, "feed/publisher");
    let expected = change(&group, &["0", "c", "revoke"], true);
    wait(&mut host, |r| {
        r["digest"] == expected["digest"] && r["fresh"] == true
    });
    stop(host);
    stop(correct);
    let source = group.fleet.dir.join("trust/voters.json");
    let saved = fs::read(&source).unwrap();
    fs::write(&source, old).unwrap();
    let mut host = follow(&group, port, 1);
    let mut publisher = publisher(&group, port, "feed/publisher");
    let rejected = wait(&mut host, |r| r["state"] == "rejected");
    assert_eq!(rejected["fresh"], false);
    assert_eq!(rejected["digest"], expected["digest"]);
    assert_eq!(
        fs::read(group.fleet.dir.join("feed/mirror-1/confirmation.json")).unwrap(),
        Vec::<u8>::new()
    );
    fs::write(&source, &saved).unwrap();
    wait(&mut host, |r| {
        r["state"] == "current" && r["fresh"] == true && r["revision"] == 1
    });
    fs::write(&source, b"incomplete").unwrap();
    let failed = wait(&mut publisher, |v| v["available"] == false);
    assert_eq!(failed["reported_current"], json!([]));
    wait(&mut host, |r| {
        r["state"] == "rejected" && r["fresh"] == false
    });
    fs::write(&source, saved).unwrap();
    wait(&mut host, |r| r["state"] == "current" && r["fresh"] == true);
    stop(host);
    stop(publisher);
}
