//! Real independently pinned publishers, forwarding agents and host mirrors.
use super::*;

#[path = "management.rs"]
mod management;

fn enroll(group: &Group) -> Value {
    let created = command(
        group,
        &["trust-keys", "feed", "trust", "2", "--redundant"],
        true,
    );
    assert_eq!(created["publishers"], 3);
    assert_eq!(created["forwarders"], 2);
    assert_eq!(created["required"], 2);
    created
}

fn publish(group: &Group, number: u8, port: u16) -> Server {
    let (server, ready) = launch(group.fleet.party().args([
        "trust-publish",
        &format!("feed/replica-{number}"),
        &port.to_string(),
        &format!("feed/publisher-{number}"),
    ]));
    assert_eq!(ready["local"]["publisher"], number);
    assert_eq!(ready["local"]["port"], port);
    server
}

fn service(group: &Group, ports: [u16; 3], n: u8, writer: bool) -> Server {
    let (op, path, key) = if writer {
        (
            "trust-replicate",
            "trust".into(),
            format!("feed/forwarder-{n}"),
        )
    } else {
        (
            "trust-follow",
            format!("feed/mirror-{n}"),
            format!("feed/host-{n}"),
        )
    };
    let (server, ready) = launch(
        group
            .fleet
            .party()
            .args([op, &path])
            .args(ports.map(|p| p.to_string()))
            .args([&key, "--poll-ms", "400"]),
    );
    assert_eq!(ready["local"]["ports"], json!(ports));
    server
}

fn stored(writer: &mut Server, policy: &Value, nodes: &[u8]) -> Value {
    let state = wait(writer, |r| {
        r["digest"] == policy["digest"] && r["stored_by"] == json!(nodes)
    });
    assert_eq!(state["quorum"], nodes.len() >= 2);
    state
}

fn confirmed(host: &mut Server, policy: &Value, nodes: &[u8]) -> Value {
    let state = wait(host, |r| {
        r["state"] == "current"
            && r["fresh"] == true
            && r["digest"] == policy["digest"]
            && r["agreed_by"] == json!(nodes)
    });
    assert_eq!(state["revision"], policy["revision"]);
    state
}

#[test]
fn live_hosts_switch_replicas_and_a_returning_stale_publisher_must_catch_up() {
    let mut world = mission(false);
    let (mut group, peers, clients) = setup();
    let initial = enroll(&group);
    let held = listeners();
    let ports = held.each_ref().map(|l| l.local_addr().unwrap().port());
    let [one, two, three] = held;
    drop(one);
    let first = publish(&group, 1, ports[0]);
    drop(two);
    let second = publish(&group, 2, ports[1]);
    let mut hosts = [
        service(&group, ports, 1, false),
        service(&group, ports, 2, false),
    ];
    // Establish the preferred publisher before adding the third route.
    for host in &mut hosts {
        let state = confirmed(host, &initial, &[1, 2]);
        assert_eq!(state["last_publisher"], 1);
    }
    drop(three);
    let third = publish(&group, 3, ports[2]);
    let mut sender = service(&group, ports, 1, true);
    let mut standby = service(&group, ports, 2, true);
    for agent in [&mut sender, &mut standby] {
        stored(agent, &initial, &[1, 2, 3]);
    }
    for host in &mut hosts {
        confirmed(host, &initial, &[1, 2, 3]);
    }
    start_regions(&mut group, peers, clients);
    let (mut admin, ready) = client(&group, "steward", 1);
    let grant = admin.run(&assign(
        &ready["local"]["head"],
        [player(0), idle(), idle(), idle()],
    ));
    assert_eq!(grant["applied"], true, "{grant}");
    let (mut player, _) = client(&group, "player-1", 2);

    // Drop kills the processes, without a handoff through their control pipes.
    drop((first, sender));
    stored(&mut standby, &initial, &[2, 3]);
    for host in &mut hosts {
        let status = confirmed(host, &initial, &[2, 3]);
        assert_eq!(status["last_publisher"], 2);
        assert!(status["switches"].as_u64().unwrap() >= 1);
    }
    let withdrawn = change(&group, &["0", "c", "revoke"], true);
    stored(&mut standby, &withdrawn, &[2, 3]);
    for host in &mut hosts {
        confirmed(host, &withdrawn, &[2, 3]);
    }
    assert_eq!(
        group.fleet.server(2).run(&json!({"op":"sync"}))["ok"],
        false
    );
    let turn = player.run(&input(&grant["head"], 0, 4));
    assert_eq!(turn["applied"], true, "{turn}");
    world.step([Input::unpack(4).unwrap(); 4]).unwrap();

    let report = report(&group, "c", 7);
    let restored = change(&group, &["1", "c", "7", &report], true);
    stored(&mut standby, &restored, &[2, 3]);
    for host in &mut hosts {
        confirmed(host, &restored, &[2, 3]);
    }
    group.fleet.joined(2, &turn["head"]);
    assert_eq!(group.fleet.export(2), world.save().unwrap());

    stop(standby);
    let mut first = publish(&group, 1, ports[0]);
    assert_eq!(first.run(&json!({"op":"status"}))["local"]["revision"], 0);
    // With one current publisher and one stale publisher a poll cannot
    // renew a confirmation, even across a restart of a host.
    drop(second);
    for host in &mut hosts {
        let state = wait(host, |r| r["state"] == "no_quorum");
        assert_eq!(state["digest"], restored["digest"]);
        assert_eq!(state["agreed_by"], json!([]));
    }
    let [old, mut other] = hosts;
    stop(old);
    fs::remove_file(group.fleet.dir.join("feed/mirror-1/confirmation.json")).unwrap();
    let mut host = service(&group, ports, 1, false);
    let stale = wait(&mut host, |r| r["state"] == "no_quorum");
    assert_eq!(stale["fresh"], false);
    assert_eq!(stale["revision"], 2);
    let mut sender = service(&group, ports, 1, true);
    stored(&mut sender, &restored, &[1, 3]);
    confirmed(&mut host, &restored, &[1, 3]);
    confirmed(&mut other, &restored, &[1, 3]);
    let second = publish(&group, 2, ports[1]);
    stored(&mut sender, &restored, &[1, 2, 3]);
    for follower in [&mut host, &mut other] {
        confirmed(follower, &restored, &[1, 2, 3]);
    }
    let export = admin.run(&json!({"op":"export"}));
    assert_eq!(export["local"]["head"], turn["head"]);
    assert_eq!(export["world_save"], json!(world.save().unwrap()));
    for server in [host, other, sender, first, second, third] {
        stop(server);
    }
}

fn publish_all(group: &Group) -> ([u16; 3], [Server; 3]) {
    let held = listeners();
    let ports = held.each_ref().map(|l| l.local_addr().unwrap().port());
    let [one, two, three] = held;
    drop(one);
    let first = publish(group, 1, ports[0]);
    drop(two);
    let second = publish(group, 2, ports[1]);
    drop(three);
    let third = publish(group, 3, ports[2]);
    (ports, [first, second, third])
}

#[test]
fn the_witnesses_can_regain_trust_before_the_owners_mirror() {
    let (mut group, peers, clients) = setup();
    let initial = enroll(&group);
    let (ports, publishers) = publish_all(&group);
    let mut witnesses = service(&group, ports, 1, false);
    let mut owner = service(&group, ports, 2, false);
    for host in [&mut witnesses, &mut owner] {
        confirmed(host, &initial, &[1, 2, 3]);
    }
    start_regions_on(&mut group, peers, clients, [2, 1, 1]);
    let head = group.fleet.status(0)["head"].clone();
    for i in 0..3 {
        group.fleet.joined(i, &head);
    }

    stop(witnesses);
    stop(owner);
    for host in 1..=2 {
        let file = format!("feed/mirror-{host}/confirmation.json");
        fs::remove_file(group.fleet.dir.join(file)).unwrap();
    }
    for i in 0..3 {
        let paused = group.fleet.observe(i, |s| {
            s["monitor"].is_null() && s["voter_trust"]["loaded"] == false
        });
        assert_eq!(paused["head"], head);
    }

    let mut witnesses = service(&group, ports, 1, false);
    confirmed(&mut witnesses, &initial, &[1, 2, 3]);
    for i in [1, 2] {
        group.fleet.observe(i, |s| {
            s["monitor"]["matched"]
                .as_array()
                .is_some_and(|m| m.len() == 1)
        });
    }
    // Keep the owner's mirror offline past the normal four-sample
    // threshold while both witnesses can already reach each other.
    thread::sleep(Duration::from_millis(2600));
    for i in [1, 2] {
        let s = group.fleet.status(i);
        assert_eq!(s["owner"], "a");
        assert_eq!(s["monitor"]["recovering"], true);
        assert_eq!(s["head"], head);
        assert_eq!(s["monitor"]["owner_misses"], 0);
    }
    let mut owner = service(&group, ports, 2, false);
    confirmed(&mut owner, &initial, &[1, 2, 3]);
    for i in 0..3 {
        let ready = group.fleet.joined(i, &head);
        assert_eq!(ready["monitor"]["recovering"], false);
    }
    stop(witnesses);
    stop(owner);
    for server in publishers {
        stop(server);
    }
}

#[test]
fn a_restarted_forwarder_cannot_publish_an_old_backup_over_current_replicas() {
    let (group, _peers, _clients) = setup();
    let initial = enroll(&group);
    let path = group.fleet.dir.join("trust/voters.json");
    let backup = fs::read(&path).unwrap();
    let (ports, [first, second, third]) = publish_all(&group);
    let mut host = service(&group, ports, 1, false);
    confirmed(&mut host, &initial, &[1, 2, 3]);
    let mut writer = service(&group, ports, 1, true);
    let withdrawn = change(&group, &["0", "b", "revoke"], true);
    stored(&mut writer, &withdrawn, &[1, 2, 3]);
    confirmed(&mut host, &withdrawn, &[1, 2, 3]);
    stop(writer);

    let current = fs::read(&path).unwrap();
    fs::write(&path, backup).unwrap();
    let mut writer = service(&group, ports, 2, true);
    let denied = wait(&mut writer, |v| v["refused_by"] == json!([1, 2, 3]));
    assert_eq!(denied["state"], "no_quorum");
    assert_eq!(denied["quorum"], false);
    assert_eq!(denied["stored_by"], json!([]));
    assert_eq!(denied["failed_routes"], json!([]));
    fs::write(&path, b"incomplete").unwrap();
    let invalid = wait(&mut writer, |v| v["state"] == "source_error");
    assert_eq!(invalid["refused_by"], json!([]));
    assert_eq!(invalid["stored_by"], json!([]));
    fs::write(&path, current).unwrap();
    stored(&mut writer, &withdrawn, &[1, 2, 3]);
    let accepted = confirmed(&mut host, &withdrawn, &[1, 2, 3]);
    assert_eq!(accepted["updates"], 1);
    for process in [host, writer, first, second, third] {
        stop(process);
    }
}

#[test]
fn no_role_downgrade_or_second_vote_via_a_duplicate_identity() {
    let (group, _peers, _clients) = setup();
    let initial = enroll(&group);
    let [s, t, silent] = listeners();
    let ports = [&s, &t, &silent].map(|l| l.local_addr().unwrap().port());
    let [a, b, c] = ports.map(|p| p.to_string());
    for args in [
        &["trust-follow", "feed/mirror-1", &a, "feed/host-1"][..],
        &["trust-follow", "feed/mirror-1", &a, &a, &b, "feed/host-1"],
        &[
            "trust-follow",
            "feed/mirror-1",
            &a,
            &b,
            &c,
            "feed/forwarder-1",
        ],
        &["trust-replicate", "trust", &a, &b, &c, "feed/host-1"],
        &["trust-replicate", "trust", &a, &b, &c, "feed/publisher-1"],
        &["trust-publish", "feed/replica-2", "0", "feed/publisher-1"],
        &["trust-publish", "trust", "0", "feed/publisher-1"],
        &["trust-publish", "feed/replica-1", "0", "feed/forwarder-1"],
    ] {
        command(&group, args, false);
    }
    // Duplicate only the public replica record. Both listeners can present
    // the very same TLS key, but the second slot requires another pin.
    let copy = group.fleet.dir.join("alias");
    fs::create_dir(&copy).unwrap();
    for name in ["writer.lock", "replica.json"] {
        fs::copy(
            group.fleet.dir.join("feed/replica-1").join(name),
            copy.join(name),
        )
        .unwrap();
    }
    drop(s);
    let first = publish(&group, 1, ports[0]);
    drop(t);
    let (alias, _) =
        launch(
            group
                .fleet
                .party()
                .args(["trust-publish", "alias", &b, "feed/publisher-1"]),
        );
    let mut host = service(&group, ports, 1, false);
    let mut writer = service(&group, ports, 1, true);
    let failed = stored(&mut writer, &initial, &[1]);
    assert_eq!(failed["failed_routes"], json!([2, 3]));
    assert_eq!(failed["refused_by"], json!([]));
    let rejected = wait(&mut host, |r| r["state"] == "no_quorum");
    assert_eq!(rejected["fresh"], false);
    assert!(rejected["last_publisher"].is_null());
    drop(alias);
    let second = publish(&group, 2, ports[1]);
    stored(&mut writer, &initial, &[1, 2]);
    confirmed(&mut host, &initial, &[1, 2]);
    for service in [host, writer, first, second] {
        stop(service);
    }
}
