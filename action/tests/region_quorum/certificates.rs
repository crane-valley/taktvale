//! Public approval and key possession are separate, even inside a live watch.
use super::*;

#[path = "voters.rs"]
mod voters;

fn issue(group: &Group, subject: &str, slot: u32) -> Value {
    let base = format!("identities/{subject}");
    let out = group
        .fleet
        .party()
        .args([
            "renew",
            &format!("{base}/{slot}"),
            &group.cluster,
            subject,
            &base,
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["cluster"], group.cluster);
    assert_eq!(reply["update"]["subject"], subject);
    assert_eq!(reply["fingerprint"].as_str().unwrap().len(), 64);
    assert!(reply["update"]["credential"]["install"]["leaf"].is_string());
    assert!(reply["update"]["credential"]["install"]["issuer"].is_string());
    reply
}

fn install(head: &Value, key: &Value) -> Value {
    json!({"op":"certificate","head":head,"update":key["update"]})
}

fn login(slot: u32) -> Value {
    json!({"op":"reauthenticate","slot":slot})
}

fn watch(group: &mut Group, request: &Value) -> Value {
    group.watch.as_mut().unwrap().0.run(request)
}

#[test]
fn clients_refresh_on_the_same_pipe_and_recover_only_with_a_new_grant() {
    let mut world = mission(false);
    let mut group =
        Group::with_transport(&world.save().unwrap(), Some(500), None, Profile::Players).0;
    let (mut steward, ready) = group.client_as("steward");
    let roles = || [player(0), player(1), observer(true), idle()];
    let before = steward.run(&assign(&ready["local"]["head"], roles()));
    assert_eq!(before["outcome"], "committed", "{before}");
    let (mut one, _) = group.client_as("player-1");
    let (mut two, _) = group.client_as("player-2");
    let (mut spectator, _) = group.client_as("player-3");
    let status = json!({"op":"status"});
    let export = json!({"op":"export"});
    let old = input(&before["head"], 0, 5);
    assert_eq!(one.run(&old)["outcome"], "pending");
    let key = issue(&group, "player-1", 1);
    let approval = install(&before["head"], &key);
    assert_eq!(one.run(&approval)["message"], "invalid_command");
    assert_eq!(steward.run(&approval)["message"], "invalid_command");
    let injected = propose(&before["local"], json!({"certificate":key["update"]}));
    denied(&mut steward, &injected);
    denied(&mut one, &injected);
    let mut wrong = approval.clone();
    wrong["update"]["subject"] = json!("steward");
    assert_eq!(
        watch(&mut group, &wrong)["message"],
        "wrong_replacement_identity"
    );
    let accepted = watch(&mut group, &approval);
    assert_eq!(accepted["outcome"], "committed", "{accepted}");
    assert_eq!(
        accepted["local"]["certificates"]["identities"]["player-1"],
        key["fingerprint"]
    );
    assert_eq!(accepted["local"]["grants"], before["local"]["grants"]);
    assert_eq!(watch(&mut group, &approval)["outcome"], "duplicate");
    assert_eq!(
        watch(&mut group, &install(&accepted["head"], &key))["message"],
        "certificate_reuse"
    );
    for bad in [
        json!(0),
        json!("../steward"),
        json!(-1),
        json!(4294967296u64),
    ] {
        assert_eq!(
            one.run(&json!({"op":"reauthenticate","slot":bad}))["message"],
            "invalid_command"
        );
    }
    let refreshed = one.run(&login(1));
    assert_eq!(refreshed["op"], "reauthenticate", "{refreshed}");
    assert_eq!(refreshed["local"]["grant"], player(0));
    assert_eq!(refreshed["local"]["head"], accepted["head"]);
    assert!(refreshed["local"].get("certificates").is_none());
    assert_eq!(one.run(&old)["message"], "stale_head");
    let lane = input(&accepted["head"], 0, 13);
    assert_eq!(
        two.run(&input(&accepted["head"], 1, 5))["outcome"],
        "pending"
    );
    let step = one.run(&lane);
    assert_eq!(step["outcome"], "committed", "{step}");
    world
        .step([13, 5, 4, 4].map(|code| Input::unpack(code).unwrap()))
        .unwrap();
    let revoke = json!({"op":"revoke","subject":"player-1","head":step["head"]});
    denied(&mut one, &revoke);
    denied(&mut spectator, &revoke);
    denied(
        &mut steward,
        &json!({"op":"revoke","subject":"steward","head":step["head"]}),
    );
    let removed = steward.run(&revoke);
    assert_eq!(removed["outcome"], "committed", "{removed}");
    assert_eq!(removed["local"]["grants"][0], idle());
    assert_eq!(
        removed["local"]["certificates"]["identities"]["player-1"],
        "revoked"
    );
    assert_eq!(steward.run(&revoke)["outcome"], "duplicate");
    assert_eq!(
        steward.run(&assign(&removed["head"], roles()))["message"],
        "certificate_revoked"
    );
    assert_eq!(
        watch(&mut group, &install(&removed["head"], &key))["message"],
        "certificate_reuse"
    );

    let second = issue(&group, "player-1", 2);
    let restored = watch(&mut group, &install(&removed["head"], &second));
    assert_eq!(restored["outcome"], "committed", "{restored}");
    assert_eq!(restored["local"]["grants"][0], idle());
    assert_eq!(one.run(&login(2))["message"], "access_denied");
    assert_eq!(one.run(&status)["message"], "reauthentication_required");
    let again = steward.run(&assign(&restored["head"], roles()));
    let back = one.run(&login(2));
    assert_eq!(back["local"]["head"], again["head"]);
    assert_eq!(one.run(&lane)["message"], "stale_head");
    assert_eq!(one.run(&input(&again["head"], 0, 5))["outcome"], "pending");
    let step = two.run(&input(&again["head"], 1, 7));
    assert_eq!(step["outcome"], "committed");
    world
        .step([5, 7, 4, 4].map(|code| Input::unpack(code).unwrap()))
        .unwrap();

    // The private pipe must stay useful even with no active steward.
    let disabled = watch(
        &mut group,
        &json!({"op":"certificate","head":step["head"],
        "update":{"subject":"steward","credential":"revoke"}}),
    );
    assert_eq!(disabled["outcome"], "committed");
    let admin = issue(&group, "steward", 5);
    let recovered = watch(&mut group, &install(&disabled["head"], &admin));
    let resumed = steward.run(&login(5));
    assert_eq!(resumed["local"]["head"], recovered["head"]);
    let state = &resumed["local"]["certificates"];
    assert_eq!(state["revision"], 5);
    assert_eq!(state["identities"]["player-1"], second["fingerprint"]);
    assert_eq!(state["identities"]["steward"], admin["fingerprint"]);
    assert_eq!(resumed["local"]["boundary"], 2);
    assert_eq!(
        spectator.run(&export)["world_save"],
        json!(world.save().unwrap())
    );
    let checked = watch(&mut group, &status);
    assert_eq!(checked["voter"]["generation"], 1);
    assert_eq!(checked["voter"]["observed"]["certificates"], *state);

    // A restarted issuer is unnecessary. Replay uses only public log data.
    group.fleet.servers[2] = None;
    group.fleet.start(2);
    assert_eq!(group.fleet.status(2)["certificates"], *state);
    assert_eq!(group.fleet.export(2), world.save().unwrap());
    let (_, reopened) = group.client_as("player-1/2");
    assert_eq!(reopened["local"]["grant"], player(0));
}
