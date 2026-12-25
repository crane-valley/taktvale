//! Independent administrative stores and a managed distribution feed.
use super::*;

fn managed(group: &Group) -> Value {
    let setup = command(
        group,
        &["trust-keys", "feed", "trust", "2", "--managed"],
        true,
    );
    assert_eq!(setup["managers"], 3);
    assert_eq!(setup["operators"], 2);
    assert_ne!(setup["feed"], setup["management"]);
    setup
}

fn manager(group: &Group, ports: [u16; 3], n: u8) -> Server {
    let (server, ready) = launch(
        group
            .fleet
            .party()
            .args(["trust-manager", &format!("feed/management/state-{n}")])
            .args(ports.map(|p| p.to_string()))
            .args([&format!("feed/management/manager-{n}"), "--poll-ms", "450"]),
    );
    let info = &ready["local"];
    assert_eq!(info["manager"], n);
    assert_eq!(info["port"], ports[n as usize - 1]);
    assert_eq!(info["available"], true);
    server
}

fn start(group: &Group) -> ([u16; 3], [Server; 3]) {
    let held = listeners();
    let ports = held.each_ref().map(|l| l.local_addr().unwrap().port());
    let mut n = 0;
    (
        ports,
        held.map(|listener| {
            drop(listener);
            n += 1;
            manager(group, ports, n)
        }),
    )
}

fn bridge(group: &Group, upstream: [u16; 3], downstream: [u16; 3], n: u8) -> Server {
    launch(
        group
            .fleet
            .party()
            .args(["trust-bridge", &format!("feed/management/reader-{n}")])
            .args(upstream.map(|p| p.to_string()))
            .arg(format!("feed/forwarder-{n}"))
            .args(downstream.map(|p| p.to_string()))
            .args(["--poll-ms", "400"]),
    )
    .0
}

fn operator(group: &Group, ports: [u16; 3], n: u8) -> Command {
    let mut cmd = group.fleet.party();
    cmd.args(["trust-admin", &format!("feed/management/operator-{n}")])
        .args(ports.map(|p| p.to_string()));
    cmd
}

fn run_admin(command: &mut Command, ok: bool) -> Value {
    let result = command.output().unwrap();
    let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(result.status.success(), ok, "{reply}");
    assert_eq!(reply["ok"], ok, "{reply}");
    reply
}

fn proposed(group: &Group, ports: [u16; 3], n: u8, at: &Value, change: &[&str]) -> Command {
    let mut cmd = operator(group, ports, n);
    cmd.arg(at["revision"].to_string())
        .arg(at["digest"].as_str().unwrap())
        .args(change);
    cmd
}

#[test]
fn a_lost_administration_host_does_not_prevent_live_withdrawal_or_replacement() {
    let mut world = mission(false);
    let (mut group, peers, clients) = setup();
    let seed = managed(&group);
    fs::rename(
        group.fleet.dir.join("trust"),
        group.fleet.dir.join("retired"),
    )
    .unwrap();
    let (up, [first, second, third]) = start(&group);
    let (down, [publisher, other, last]) = publish_all(&group);
    let mut primary = bridge(&group, up, down, 1);
    let mut standby = bridge(&group, up, down, 2);
    let mut hosts = [
        service(&group, down, 1, false),
        service(&group, down, 2, false),
    ];
    for sender in [&mut primary, &mut standby] {
        wait(sender, |r| {
            r["authority"]["agreed_by"] == json!([1, 2, 3]) && r["quorum"] == true
        });
    }
    for host in &mut hosts {
        confirmed(host, &seed, &[1, 2, 3]);
    }
    start_regions(&mut group, peers, clients);
    let (mut admin, ready) = client(&group, "steward", 1);
    let grant = admin.run(&assign(
        &ready["local"]["head"],
        [player(0), idle(), idle(), idle()],
    ));
    assert_eq!(grant["applied"], true, "{grant}");
    let (mut player, _) = client(&group, "player-1", 2);

    // Crash the preferred manager, the co-located bridge and one publisher.
    drop((first, primary, publisher));
    let before = run_admin(operator(&group, up, 1).arg("inspect"), true);
    assert_eq!(before["authority"]["agreed_by"], json!([2, 3]));
    assert_eq!(before["authority"]["management"], seed["management"]);
    let mut withdraw = proposed(&group, up, 1, &before, &["c", "revoke"]);
    let revoked = run_admin(&mut withdraw, true);
    assert_eq!(revoked["attempted"], json!([1, 2]));
    assert_eq!(revoked["learned_by"], json!([2, 3]));
    assert_eq!(revoked["revision"], 1);
    let live = stored(&mut standby, &revoked, &[2, 3]);
    assert_eq!(live["authority"]["agreed_by"], json!([2, 3]));
    assert_eq!(live["authority"]["last_manager"], 2);
    for host in &mut hosts {
        confirmed(host, &revoked, &[2, 3]);
    }
    assert_eq!(
        group.fleet.server(2).run(&json!({"op":"sync"}))["ok"],
        false
    );
    let turn = player.run(&input(&grant["head"], 0, 4));
    assert_eq!(turn["applied"], true, "{turn}");
    world.step([Input::unpack(4).unwrap(); 4]).unwrap();

    drop(second);
    let outage = wait(&mut standby, |v| v["state"] == "authority_unavailable");
    assert_eq!(outage["authority"]["quorum"], false);
    assert_eq!(outage["stored_by"], json!([]));
    let issue = report(&group, "c", 7);
    let mut install = proposed(&group, up, 1, &revoked, &["c", "7", &issue]);
    run_admin(&mut install, false);
    run_admin(operator(&group, up, 1).arg("inspect"), false);
    let checkpoint = |at: &Value| {
        let mut command = operator(&group, up, 2);
        command.args([
            "checkpoint",
            &at["revision"].to_string(),
            at["digest"].as_str().unwrap(),
            "next-seed",
        ]);
        command
    };
    run_admin(&mut checkpoint(&revoked), false);
    assert!(!group.fleet.dir.join("next-seed").exists());
    // The successful withdrawal survives a prolonged outage. Two live
    // publishers cannot keep confirming it without two managers.
    for host in &mut hosts {
        let timed_out = wait(host, |v| v["state"] == "no_quorum" && v["fresh"] == false);
        assert_eq!(timed_out["revision"], revoked["revision"]);
        assert_eq!(timed_out["digest"], revoked["digest"]);
    }
    let mut first = manager(&group, up, 1);
    wait(&mut first, |s| s["digest"] == revoked["digest"]);
    let restored = run_admin(&mut install, true);
    assert_eq!(restored["learned_by"], json!([1, 3]));
    assert_eq!(restored["revision"], 2);
    let recovered = stored(&mut standby, &restored, &[2, 3]);
    assert_eq!(recovered["authority"]["agreed_by"], json!([1, 3]));
    for host in &mut hosts {
        confirmed(host, &restored, &[2, 3]);
    }
    run_admin(&mut checkpoint(&revoked), false);
    assert!(!group.fleet.dir.join("next-seed").exists());
    let saved = run_admin(&mut checkpoint(&restored), true);
    assert_eq!(saved["authority"]["agreed_by"], json!([1, 3]));
    assert_eq!(saved["digest"], restored["digest"]);
    run_admin(&mut checkpoint(&restored), false);
    let fresh = command(
        &group,
        &["trust-keys", "new-feed", "next-seed", "1", "--managed"],
        true,
    );
    assert_eq!(fresh["digest"], restored["digest"]);
    assert_eq!(fresh["revision"], 2);
    assert_ne!(fresh["management"], seed["management"]);
    assert_ne!(fresh["feed"], seed["feed"]);
    group.fleet.joined(2, &turn["head"]);
    assert_eq!(group.fleet.export(2), world.save().unwrap());
    let mut second = manager(&group, up, 2);
    wait(&mut second, |s| s["digest"] == restored["digest"]);
    let retried = run_admin(&mut withdraw, true);
    assert_eq!(retried["repeated"], true);
    assert_eq!(retried["request"], revoked["request"]);
    assert_eq!(retried["digest"], revoked["digest"]);
    assert_eq!(retried["current"]["digest"], restored["digest"]);
    let current = run_admin(operator(&group, up, 2).arg("inspect"), true);
    assert_eq!(current["digest"], restored["digest"]);
    assert_eq!(current["members"][2]["slot"], 7);
    for service in hosts {
        stop(service);
    }
    for service in [standby, other, last, first, second, third] {
        stop(service);
    }
}

#[test]
fn managed_publishers_start_without_authority_even_with_matching_durable_snapshots() {
    let (group, _peers, _clients) = setup();
    let seed = managed(&group);
    let (down, publishers) = publish_all(&group);
    let mut host = service(&group, down, 1, false);
    let initial = wait(&mut host, |v| v["polls"] != 0);
    assert_eq!(initial["fresh"], false, "{initial}");
    assert_eq!(initial["state"], "no_quorum");
    let (up, _managers) = start(&group);
    let bridge = bridge(&group, up, down, 1);
    confirmed(&mut host, &seed, &[1, 2, 3]);
    drop((host, bridge, publishers));
}

#[test]
fn an_isolated_publication_group_expires_then_catches_up_without_restarting_the_game() {
    let (mut group, peers, clients) = setup();
    let seed = managed(&group);
    let (up, _managers) = start(&group);
    let (down, mut publishers) = publish_all(&group);
    let sender = bridge(&group, up, down, 1);
    let mut host = service(&group, down, 1, false);
    confirmed(&mut host, &seed, &[1, 2, 3]);
    start_regions_on(&mut group, peers, clients, [1; 3]);
    let (mut admin, ready) = client(&group, "steward", 1);
    let original = &ready["local"]["head"];
    let save = group.fleet.export(0);

    // Leave all three publishers, the follower and the game running.
    // They cannot see the withdrawal, even though all three managers agree.
    stop(sender);
    let mut command = proposed(&group, up, 1, &seed, &["c", "revoke"]);
    let revoked = run_admin(&mut command, true);
    let expired = wait(&mut host, |v| {
        v["fresh"] == false && v["state"] == "no_quorum"
    });
    assert_eq!(expired["digest"], seed["digest"]);
    assert_eq!(expired["agreed_by"], json!([]));
    for publisher in &mut publishers {
        let local = wait(publisher, |v| v["authority_fresh"] == false);
        assert_eq!(local["available"], false);
        assert_eq!(local["reported_current"], json!([]));
    }
    for i in 0..3 {
        let local = group.fleet.observe(i, |s| s["monitor"].is_null());
        assert_eq!(local["voter_trust"]["loaded"], false);
        assert_eq!(local["head"], *original);
        assert_eq!(group.fleet.export(i), save);
    }
    assert_eq!(
        group.fleet.server(0).run(&json!({"op":"sync"}))["ok"],
        false
    );

    let _restored = bridge(&group, up, down, 2);
    confirmed(&mut host, &revoked, &[1, 2, 3]);
    group
        .fleet
        .observe(0, |s| s["monitor"]["matched"] == json!(["b"]));
    let current = admin.run(&json!({"op":"status"}));
    assert_eq!(current["local"]["head"], *original, "{current}");
    assert_eq!(
        current["local"]["voter_trust"]["revision"],
        revoked["revision"]
    );
    assert_eq!(
        group.fleet.server(2).run(&json!({"op":"sync"}))["ok"],
        false
    );
    let grant = admin.run(&assign(original, [player(0), idle(), idle(), idle()]));
    assert_eq!(grant["applied"], true, "{grant}");
    let (mut player, _) = client(&group, "player-1", 1);
    let turn = player.run(&input(&grant["head"], 0, 4));
    assert_eq!(turn["applied"], true, "{turn}");
    let duplicate = player.run(&input(&grant["head"], 0, 4));
    assert_eq!(duplicate["outcome"], "duplicate", "{duplicate}");
    assert_eq!(duplicate["head"], turn["head"]);
    let mut expected = mission(false);
    expected.step([Input::unpack(4).unwrap(); 4]).unwrap();
    assert_eq!(group.fleet.export(0), expected.save().unwrap());
    assert_eq!(group.fleet.export(1), expected.save().unwrap());
    assert_eq!(group.fleet.export(2), save);
}

#[test]
fn a_crashed_voter_waits_for_its_follower_then_rejoins_under_the_same_watch() {
    let (mut group, peers, clients) = setup();
    let seed = managed(&group);
    let (up, _managers) = start(&group);
    let (down, _publishers) = publish_all(&group);
    let _sender = bridge(&group, up, down, 1);
    let mut first = service(&group, down, 1, false);
    let mut second = service(&group, down, 2, false);
    confirmed(&mut first, &seed, &[1, 2, 3]);
    confirmed(&mut second, &seed, &[1, 2, 3]);
    run_regions(&mut group, peers, clients, [1, 2, 2], Some(16_000));
    let (mut admin, ready) = client(&group, "steward", 2);

    // A first loses its follower, then fails to persist a promise. By
    // the first restart its last confirmation has necessarily expired.
    stop(first);
    let blocker = group.fleet.dir.join("a/staging.tmp");
    fs::create_dir(&blocker).unwrap();
    admin.send(&assign(
        &ready["local"]["head"],
        [player(0), idle(), idle(), idle()],
    ));
    let watch = group.watch.as_mut().unwrap();
    watch.wait("backoff", 1);
    fs::remove_dir(blocker).unwrap();
    let moved = admin.read();
    assert_eq!(moved["applied"], true, "{moved}");
    assert_eq!(moved["route"]["member"], "b");
    let pending = watch.wait("waiting_for_trust", 1);
    assert_eq!(pending["attempt"], 1);
    assert!(pending.get("pid").is_none());
    assert!(TcpStream::connect(("127.0.0.1", group.ports[0])).is_err());

    let mut first = service(&group, down, 1, false);
    confirmed(&mut first, &seed, &[1, 2, 3]);
    let watch = group.watch.as_mut().unwrap();
    let end = Instant::now() + Duration::from_secs(22);
    loop {
        let observed = &watch.wait("running", 2)["observed"];
        if observed["rejoin"]["state"] == "matched" {
            assert_eq!(observed["rejoin"]["remaining"], 0);
            assert_eq!(observed["head"], moved["head"]);
            assert_eq!(observed["owner"], "b");
            break;
        }
        assert!(Instant::now() < end, "{observed}");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn racing_operators_cannot_withdraw_different_voters_for_one_parent() {
    let (group, _peers, _clients) = setup();
    let initial = managed(&group);
    let (ports, mut managers) = start(&group);
    let changes = [["a", "revoke"], ["b", "revoke"]];
    let submissions = changes
        .iter()
        .enumerate()
        .map(|(i, change)| {
            proposed(&group, ports, i as u8 + 1, &initial, change)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut successes = 0;
    for sub in submissions {
        let output = sub.wait_with_output().unwrap();
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["ok"], output.status.success());
        successes += usize::from(output.status.success());
    }
    assert!(successes <= 1);
    // Contention may leave both callers without a receipt. Retrying the
    // same requests must complete any prior decision without rebasing.
    if successes == 0 {
        for change in &changes {
            let result = proposed(&group, ports, 1, &initial, change)
                .output()
                .unwrap();
            if result.status.success() {
                break;
            }
        }
    }
    for manager in &mut managers {
        wait(manager, |r| r["revision"] == 1);
    }
    let state = run_admin(operator(&group, ports, 2).arg("inspect"), true);
    assert_eq!(state["revision"], 1);
    assert_eq!(state["authority"]["agreed_by"], json!([1, 2, 3]));
    let [a, b, c] = [0, 1, 2].map(|i| state["members"][i].as_str().unwrap());
    assert!(matches!(
        (a, b),
        ("original", "revoked") | ("revoked", "original")
    ));
    assert_eq!(c, "original");
    drop(managers);
    let (ports, _managers) = start(&group);
    for (i, change) in changes.iter().enumerate() {
        let winner = state["members"][i] == "revoked";
        let replay = run_admin(&mut proposed(&group, ports, 1, &initial, change), winner);
        if winner {
            assert_eq!(replay["digest"], state["digest"]);
            assert_eq!(replay["repeated"], true);
        }
    }
    let wrong = json!({"revision":1,"digest":initial["digest"]});
    run_admin(
        &mut proposed(&group, ports, 2, &wrong, &["c", "revoke"]),
        false,
    );
    let unchanged = run_admin(operator(&group, ports, 1).arg("inspect"), true);
    assert_eq!(unchanged["digest"], state["digest"]);
}

#[test]
fn managed_credentials_are_bound_to_one_role_group_and_store() {
    let (group, _peers, _clients) = setup();
    managed(&group);
    command(
        &group,
        &["trust-keys", "other", "trust", "1", "--managed"],
        true,
    );
    for args in [
        &[
            "trust-replicate",
            "trust",
            "1",
            "2",
            "3",
            "feed/forwarder-1",
        ][..],
        &[
            "trust-manager",
            "feed/management/state-1",
            "1",
            "1",
            "3",
            "feed/management/manager-1",
        ],
        &[
            "trust-admin",
            "feed/management/reader-1",
            "1",
            "2",
            "3",
            "inspect",
        ],
        &[
            "trust-admin",
            "feed/management/manager-1",
            "1",
            "2",
            "3",
            "inspect",
        ],
        &["trust-admin", "feed/forwarder-1", "1", "2", "3", "inspect"],
        &[
            "trust-bridge",
            "feed/management/reader-2",
            "1",
            "2",
            "3",
            "feed/forwarder-1",
            "4",
            "5",
            "6",
        ],
        &[
            "trust-bridge",
            "other/management/reader-1",
            "1",
            "2",
            "3",
            "feed/forwarder-1",
            "4",
            "5",
            "6",
        ],
        &[
            "trust-bridge",
            "feed/management/operator-1",
            "1",
            "2",
            "3",
            "feed/forwarder-1",
            "4",
            "5",
            "6",
        ],
        &[
            "trust-publish",
            "feed/management/state-1",
            "0",
            "feed/management/manager-1",
        ],
    ] {
        command(&group, args, false);
    }
    let held = listeners();
    let ports = held.each_ref().map(|l| l.local_addr().unwrap().port());
    let [a, b, c] = ports.map(|p| p.to_string());
    drop(held);
    for key in [
        "other/management/manager-1",
        "feed/management/manager-2",
        "feed/management/operator-1",
    ] {
        command(
            &group,
            &["trust-manager", "feed/management/state-1", &a, &b, &c, key],
            false,
        );
    }
    let _one = manager(&group, ports, 1);
    let _two = manager(&group, ports, 2);
    command(
        &group,
        &[
            "trust-admin",
            "other/management/operator-1",
            &a,
            &b,
            &c,
            "inspect",
        ],
        false,
    );
    run_admin(
        operator(&group, [ports[1], ports[0], ports[2]], 1).arg("inspect"),
        false,
    );
    run_admin(operator(&group, ports, 1).arg("inspect"), true);
}

#[test]
fn a_damaged_manager_cannot_block_the_surviving_pair_or_rejoin_with_lost_votes() {
    let (group, _peers, _clients) = setup();
    let seed = managed(&group);
    let (ports, [mut broken, second, third]) = start(&group);
    let record = group.fleet.dir.join("feed/management/state-1/manager.json");
    let mut bytes = fs::read(&record).unwrap();
    // Preserve the JSON shape and damage only the persisted checksum.
    let last = bytes.len() - 3;
    assert!(bytes[last].is_ascii_hexdigit());
    bytes[last] = if bytes[last] == b'0' { b'1' } else { b'0' };
    fs::write(&record, bytes).unwrap();
    wait(&mut broken, |v| v["available"] == false);
    let result = run_admin(
        &mut proposed(&group, ports, 1, &seed, &["c", "revoke"]),
        true,
    );
    assert_eq!(result["attempted"], json!([1, 2]));
    assert_eq!(result["learned_by"], json!([2, 3]));
    let confirmed = run_admin(operator(&group, ports, 1).arg("inspect"), true);
    assert_eq!(confirmed["digest"], result["digest"]);
    assert_eq!(confirmed["authority"]["agreed_by"], json!([2, 3]));
    drop(broken);
    let [a, b, c] = ports.map(|n| n.to_string());
    command(
        &group,
        &[
            "trust-manager",
            "feed/management/state-1",
            &a,
            &b,
            &c,
            "feed/management/manager-1",
        ],
        false,
    );
    for process in [second, third] {
        stop(process);
    }
}
