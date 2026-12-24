//! A local operator selects voter certificates independently of the game.
use super::*;

#[path = "distribution.rs"]
mod distribution;

fn report(group: &Group, member: &str, slot: u32) -> String {
    let dir = format!("identities/{member}");
    let file = format!("{member}-{slot}.json");
    let output = group
        .fleet
        .party()
        .args([
            "renew",
            &format!("{dir}/{slot}"),
            &group.cluster,
            member,
            &dir,
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["member"], member);
    assert!(result.get("update").is_none());
    fs::write(group.fleet.dir.join(&file), output.stdout).unwrap();
    file
}

fn change(group: &Group, args: &[&str], success: bool) -> Value {
    let output = group
        .fleet
        .party()
        .args(["voter", "trust"])
        .args(args)
        .output()
        .unwrap();
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.success(), success, "{result}");
    assert_eq!(result["ok"], success, "{result}");
    result
}

#[test]
fn replace_a_live_owner_then_revoke_and_restore_a_witness() {
    let mut world = mission(false);
    let mut group = Group::with_trust(
        &world.save().unwrap(),
        Some(500),
        None,
        Profile::Players,
        true,
    )
    .0;
    let (mut admin, start) = group.client_as("steward");
    let grant = admin.run(&assign(
        &start["local"]["head"],
        [player(0), idle(), idle(), idle()],
    ));
    assert_eq!(grant["outcome"], "committed", "{grant}");
    let (mut client, _) = group.client_as("player-1");
    let current = watch(&mut group, &json!({"op":"status"}));
    let owner = report(&group, "a", 1);
    assert_eq!(
        change(&group, &["0", "c", "1", &owner], false)["message"],
        "wrong_voter_issue"
    );
    let approved = change(&group, &["0", "a", "1", &owner], true);
    assert_eq!(approved["revision"], 1);
    assert_eq!(
        change(&group, &["0", "a", "revoke"], false)["message"],
        "stale_trust_revision"
    );
    assert_eq!(
        change(&group, &["1", "a", "1", &owner], false)["message"],
        "certificate_reuse"
    );
    let refreshed = client.run(&json!({"op":"status"}));
    assert_eq!(refreshed["local"]["head"], grant["head"]);
    assert_eq!(
        refreshed["route"]["voter_trust"]["digest"],
        approved["digest"]
    );
    assert_eq!(refreshed["route"]["voter_trust"]["loaded"], true);
    assert_eq!(
        watch(&mut group, &json!({"op":"status"}))["voter"]["pid"],
        current["voter"]["pid"]
    );

    let paused = change(&group, &["1", "c", "revoke"], true);
    assert_eq!(paused["members"][2], "revoked");
    let sync = json!({"op":"sync"});
    assert_eq!(group.fleet.server(2).run(&sync)["message"], "no_source");
    let first = client.run(&input(&grant["head"], 0, 4));
    assert_eq!(first["outcome"], "committed", "{first}");
    world.step([Input::unpack(4).unwrap(); 4]).unwrap();
    assert_eq!(group.fleet.status(2)["head"], grant["head"]);
    let witness = report(&group, "c", 2);
    let result = change(&group, &["2", "c", "2", &witness], true);
    assert_eq!(result["revision"], 3);
    assert_eq!(group.fleet.server(2).run(&sync)["ok"], true);
    assert_eq!(group.fleet.joined(2, &first["head"])["head"], first["head"]);

    // Two remaining voters must agree, including the renewed witness.
    group.fleet.servers[1] = None;
    let key = issue(&group, "player-1", 1);
    let decision = watch(&mut group, &install(&first["head"], &key));
    assert_eq!(decision["outcome"], "committed", "{decision}");
    assert_eq!(client.run(&login(1))["local"]["head"], decision["head"]);
    let second = client.run(&input(&decision["head"], 0, 4));
    assert_eq!(second["outcome"], "committed", "{second}");
    world.step([Input::unpack(4).unwrap(); 4]).unwrap();
    assert_eq!(group.fleet.export(2), world.save().unwrap());
    assert_eq!(
        admin.run(&json!({"op":"export"}))["world_save"],
        json!(world.save().unwrap())
    );

    // The voter record requires this profile even after a clean restart.
    group.fleet.servers[2] = None;
    let blocked = group
        .fleet
        .party()
        .args(["serve", "c", "c", GROUP])
        .args(group.fleet.ports.map(|p| p.to_string()))
        .args(["--tls", "identities/c"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!blocked.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&blocked.stdout).unwrap()["message"],
        "voter_trust_required"
    );
    fs::remove_file(group.fleet.dir.join("identities/c/region-key.pk8")).unwrap();
    group.fleet.start(2);
    assert_eq!(group.fleet.export(2), world.save().unwrap());
    group.fleet.start(1);
    let joined = group.fleet.joined(1, &second["head"]);
    assert_eq!(joined["head"], second["head"]);
    assert_eq!(joined["certificates"], decision["local"]["certificates"]);

    // With B and C caught up, withdraw the running owner without killing it.
    // The two restarted voters above listen only on their voter ports.
    let withdrawn = change(&group, &["3", "a", "revoke"], true);
    assert_eq!(withdrawn["members"][0], "revoked");
    let takeover = group.fleet.observe(1, |s| s["owner"] == "b");
    assert_ne!(takeover["head"], second["head"]);
    assert_eq!(takeover["boundary"], second["local"]["boundary"]);
    assert_eq!(takeover["certificates"], joined["certificates"]);
    assert_eq!(
        change(&group, &["4", "a", "1", &owner], false)["message"],
        "certificate_reuse"
    );
    let replacement = report(&group, "a", 2);
    let restored = change(&group, &["4", "a", "2", &replacement], true);
    assert_eq!(restored["revision"], 5);
    let healthy = group.fleet.joined(1, &takeover["head"]);
    assert_eq!(healthy["voter_trust"]["digest"], restored["digest"]);
    assert_eq!(group.fleet.export(1), world.save().unwrap());
    assert_eq!(
        watch(&mut group, &json!({"op":"status"}))["voter"]["pid"],
        current["voter"]["pid"]
    );
}
