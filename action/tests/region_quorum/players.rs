//! Live roster changes and individual inputs through real client processes.
use super::*;
#[path = "certificates.rs"]
mod certificates;

fn player(seat: u8) -> Value {
    json!({"role":"player","seat":seat,"export":false})
}

fn observer(export: bool) -> Value {
    json!({"role":"observer","export":export})
}

fn assign(head: &Value, grants: [Value; 4]) -> Value {
    json!({"op":"roster","head":head,"grants":grants})
}

fn input(head: &Value, seat: u8, code: u8) -> Value {
    json!({"op":"input","head":head,"seat":seat,"code":code})
}

fn denied(client: &mut Server, request: &Value) {
    let reply = client.run(request);
    assert_eq!(
        reply,
        json!({"version":1,"ok":false,"message":"access_denied"})
    );
}

fn idle() -> Value {
    json!({"role":"disabled"})
}

#[test]
fn an_authenticated_player_can_only_act_with_the_live_grant() {
    let mut world = mission(true);
    let mut group = Group::with_transport(&world.save().unwrap(), None, None, Profile::Players).0;
    let (mut steward, ready) = group.client_as("steward");
    let first = &ready["local"]["head"];
    let export = json!({"op":"export"});
    let status = json!({"op":"status"});
    assert_eq!(
        ready["local"]["grants"],
        json!([idle(), idle(), idle(), idle()])
    );
    let mut locked = RegionClient::authenticated(
        &group.cluster,
        group.ports,
        &group.fleet.dir.join("identities/player-1"),
    )
    .unwrap();
    assert_eq!(
        locked
            .request(br#"{"op":"status"}"#)
            .unwrap_err()
            .to_string(),
        "access_denied"
    );

    let roster = assign(
        first,
        [player(1), player(0), observer(false), observer(true)],
    );
    for bad in [player(0), player(4), player(255)] {
        let invalid = assign(first, [bad, player(0), idle(), idle()]);
        assert_eq!(steward.run(&invalid)["message"], "invalid_seat_assignment");
    }
    for bad in [
        json!({"role":"steward"}),
        json!({"role":"player","seat":0}),
        json!({"role":"disabled","export":true}),
    ] {
        assert_eq!(
            steward.run(&assign(first, [bad, idle(), idle(), idle()]))["message"],
            "invalid_command"
        );
    }
    assert!(group.fleet.status(0)["promised"].is_null());
    let granted = steward.run(&roster);
    assert_eq!(granted["outcome"], "committed", "{granted}");
    let head = &granted["head"];
    assert_ne!(head, first);
    assert_eq!(granted["local"]["boundary"], 0);
    assert_eq!(granted["local"]["grants"], roster["grants"]);
    assert_eq!(steward.run(&roster)["outcome"], "duplicate");
    assert_eq!(
        steward.run(&export)["world_save"],
        json!(world.save().unwrap())
    );
    let (mut one, info) = group.client_as("player-1");
    let (mut two, _) = group.client_as("player-2");
    let (mut three, _) = group.client_as("player-3");
    let (mut four, _) = group.client_as("player-4");
    assert_eq!(info["local"]["player"], "player-1");
    assert_eq!(info["local"]["grant"], player(1));
    assert!(info["local"].get("grants").is_none());
    assert!(info["local"].get("monitor").is_none());
    denied(&mut one, &export);
    denied(&mut three, &export);
    assert_eq!(
        four.run(&export)["world_save"],
        json!(world.save().unwrap())
    );
    let lane = input(head, 1, 14);
    denied(&mut one, &input(head, 0, 14));
    denied(&mut three, &lane);
    denied(&mut four, &lane);
    denied(&mut steward, &lane);
    denied(&mut one, &roster);
    denied(&mut one, &propose(&granted["local"], json!({"advance":44})));
    let whole = propose(&granted["local"], json!({"step":[14,14,4,4]}));
    denied(&mut one, &whole);
    denied(&mut steward, &whole);
    assert_eq!(
        group.fleet.server(0).run(&whole)["message"],
        "access_denied"
    );
    let mut forged = lane.clone();
    forged["player"] = json!("player-2");
    assert_eq!(one.run(&forged)["message"], "invalid_command");
    assert_eq!(one.run(&input(head, 1, 63))["message"], "invalid_control");
    for _ in 0..2 {
        let reply = one.run(&lane);
        assert_eq!(reply["outcome"], "pending", "{reply}");
        assert_eq!(reply["applied"], false);
        assert!(reply.get("head").is_none());
    }
    assert_eq!(one.run(&input(head, 1, 4))["message"], "conflicting_input");
    assert_eq!(group.fleet.status(0)["slots"], 1);
    let step = two.run(&input(head, 0, 14));
    assert_eq!(step["outcome"], "committed", "{step}");
    assert_eq!(step["local"]["owner"], "b");
    assert!(step.get("chosen").is_none());
    world
        .step([14, 14, 4, 4].map(|code| Input::unpack(code).unwrap()))
        .unwrap();
    assert_eq!(
        four.run(&export)["world_save"],
        json!(world.save().unwrap())
    );
    let duplicate = one.run(&lane);
    assert_eq!(duplicate["outcome"], "duplicate");
    assert_eq!(duplicate["head"], step["head"]);
    assert!(duplicate.get("chosen").is_none());
    assert_eq!(one.run(&input(head, 1, 4))["message"], "stale_head");

    // Remove a pending lane, transfer its seat and revoke a live exporter.
    let old = input(&step["head"], 1, 62);
    assert_eq!(one.run(&old)["outcome"], "pending");
    let swapped = steward.run(&assign(
        &step["head"],
        [idle(), player(0), player(1), observer(false)],
    ));
    let current = &swapped["head"];
    assert_eq!(swapped["local"]["boundary"], 1);
    denied(&mut four, &export);
    denied(&mut one, &status);
    denied(&mut one, &old);
    denied(&mut one, &lane);
    assert_eq!(three.run(&status)["local"]["grant"], player(1));
    assert_eq!(three.run(&old)["message"], "stale_head");
    assert_eq!(three.run(&lane)["message"], "stale_head");
    assert_eq!(two.run(&input(current, 0, 3))["outcome"], "pending");
    assert_eq!(three.run(&input(current, 1, 3))["outcome"], "committed");
    world
        .step([3, 3, 4, 4].map(|code| Input::unpack(code).unwrap()))
        .unwrap();
    for i in 0..3 {
        assert_eq!(group.fleet.status(i)["grants"], swapped["local"]["grants"]);
        assert_eq!(group.fleet.export(i), world.save().unwrap());
    }
}

#[test]
fn four_concurrent_players_commit_one_step_in_seat_order() {
    let mut world = mission(false);
    let group = Group::with_transport(&world.save().unwrap(), None, None, Profile::Players).0;
    let (mut steward, ready) = group.client_as("steward");
    let seats = [3, 1, 0, 2];
    let granted = steward.run(&assign(&ready["local"]["head"], seats.map(player)));
    let mut clients =
        ["player-1", "player-2", "player-3", "player-4"].map(|id| group.client_as(id).0);
    let mut head = granted["head"].clone();
    for turn in 0..4 {
        let codes = [5, 13, 30, 62];
        let commands = seats.map(|seat| input(&head, seat, codes[usize::from(seat)]));
        for i in (0..4).map(|n| (n + turn) % 4) {
            clients[i].send(&commands[i]);
        }
        for client in &mut clients {
            let reply = client.read();
            assert_eq!(reply["ok"], true, "{reply}");
            assert!(matches!(
                reply["outcome"].as_str(),
                Some("pending" | "committed" | "duplicate")
            ));
        }
        world
            .step(codes.map(|code| Input::unpack(code).unwrap()))
            .unwrap();
        let saved = steward.run(&json!({"op":"export"}));
        assert_eq!(saved["world_save"], json!(world.save().unwrap()));
        assert_eq!(saved["local"]["slots"], turn + 2);
        head = saved["local"]["head"].clone();
        for (client, request) in clients.iter_mut().zip(commands) {
            let retry = client.run(&request);
            assert_eq!(retry["outcome"], "duplicate");
            assert_eq!(retry["head"], head);
        }
    }
}

#[test]
fn failover_requires_resubmission_and_restart_preserves_revocation() {
    let mut world = mission(false);
    let mut group = Group::with_transport(&world.save().unwrap(), None, None, Profile::Players).0;
    let (mut steward, ready) = group.client_as("steward");
    let granted = steward.run(&assign(
        &ready["local"]["head"],
        [player(2), player(3), idle(), idle()],
    ));
    let (mut one, _) = group.client_as("player-1");
    let (mut two, _) = group.client_as("player-2");
    let lane = input(&granted["head"], 2, 5);
    assert_eq!(one.run(&lane)["outcome"], "pending");
    group.fleet.servers[0] = None;
    group.fleet.observe(1, |r| r["owner"] == "b");
    let other = two.run(&input(&granted["head"], 3, 7));
    assert_eq!(other["outcome"], "pending", "{other}");
    let receipt = one.run(&lane);
    assert_eq!(receipt["outcome"], "committed", "{receipt}");
    assert_eq!(receipt["route"]["member"], "b");
    world
        .step([4, 4, 5, 7].map(|code| Input::unpack(code).unwrap()))
        .unwrap();
    let update = assign(&receipt["head"], [idle(), observer(true), idle(), idle()]);
    let revoke = steward.run(&update);
    assert_eq!(revoke["applied"], true);
    denied(&mut one, &lane);
    let save = two.run(&json!({"op":"export"}));
    assert_eq!(save["world_save"], json!(world.save().unwrap()));
    group.fleet.start(0);
    let joined = group.fleet.joined(0, &revoke["head"]);
    assert_eq!(joined["grants"], update["grants"]);
    assert_eq!(group.fleet.export(0), world.save().unwrap());
    group.fleet.servers[0] = None;
    group.fleet.start(0);
    assert_eq!(group.fleet.status(0)["grants"], update["grants"]);
    assert_eq!(group.fleet.export(0), world.save().unwrap());
}
