use super::*;
use taktvale_expedition::{
    frontier::{Mission, SAMPLE, Timeline},
    host::{Log, Recording, Voyage},
};
use taktvale_settlement::{
    Plan,
    host::{Store, Village, found},
};

fn request(game: &str, from: u32, through: u32) -> Value {
    json!({"version":1,"game":game,"observed":{"sample":true},"from":from,"through":through})
}

fn recover(root: &Path, req: &Value) -> Value {
    invoke(
        &["--read-only", "project", "recover", root.to_str().unwrap()],
        req.to_string().as_bytes(),
        0,
    )
}

fn write(root: &Path, req: &Value, grant: &str, code: i32) -> Value {
    invoke(
        &["project", "write", root.to_str().unwrap(), grant],
        req.to_string().as_bytes(),
        code,
    )
}

fn call(client: &mut Client, name: &str, req: &Value) -> Value {
    let first = client.call(name, json!({"request":req}));
    paging::assemble(first, |args| Ok(client.call("page", args))).unwrap()
}

fn expedition(root: &Path) {
    let mission = Mission::read(SAMPLE.as_bytes()).unwrap();
    let log = Timeline::begin(mission, None).unwrap();
    drop(log.create(root).unwrap());
}

fn village(root: &Path) -> Plan {
    let plan = Plan::read(taktvale_settlement::SAMPLE.as_bytes()).unwrap();
    drop(found(&plan.map).unwrap().create(root).unwrap());
    plan
}

#[test]
fn separate_store_catalog_shares_the_cli_schema_and_cannot_widen_a_grant() {
    let tmp = Root::new("project-catalog");
    let path = tmp.0.join("store");
    expedition(&path);
    let req = request("emberford", 0, 5);
    let mut host = tmp.client(&["--project-store", "store"]);
    let first = host.rpc("tools/list", json!({}))["result"].take();
    let rest = host.rpc("tools/list", json!({"cursor":first["nextCursor"]}))["result"].take();
    let schema = invoke(&["project", "store-schema"], &[], 0);
    check_refs(&schema["schema"], &schema["schema"]);
    assert_eq!(first["tools"][0]["name"], "taktvale_page");
    for (tool, verb, read) in [
        (&first["tools"][1], "recover", true),
        (&rest["tools"][0], "write", false),
    ] {
        assert_eq!(tool["name"], format!("taktvale_project_{verb}"));
        assert_eq!(tool["annotations"]["readOnlyHint"], read);
        let mut shape = tool["inputSchema"]["properties"]["request"].clone();
        shape["$defs"] = tool["inputSchema"]["$defs"].clone();
        assert_eq!(schema["schema"], shape);
    }
    let plan = recover(&path, &req);
    assert_eq!(plan, call(&mut host, "project_recover", &req));
    let id = plan["approval"].as_str().unwrap();
    assert_eq!(
        call(&mut host, "project_write", &req)["error"]["code"],
        "write_denied"
    );
    assert_eq!(
        host.call("project_write", json!({"request":req,"approval":id}))["error"]["code"],
        "unknown_argument"
    );
    assert_eq!(
        host.call("project_recover", json!({"request":req,"path":"other"}))["error"]["code"],
        "unknown_argument"
    );
    // Keep the request valid but exceed a typical pipe buffer so the writer
    // can observe the early refusal even when it runs first.
    let mut denied = req.to_string().into_bytes();
    denied.resize(256 * 1024, b' ');
    assert_eq!(
        invoke_in(
            &["--read-only", "project", "write", "store", id],
            &denied,
            4,
            Some(&tmp.0)
        )["error"]["code"],
        "write_denied"
    );
    for flags in [
        &[][..],
        &["--projects"],
        &["--allow-save", id],
        &["--allow-apply", id],
    ] {
        let mut old = tmp.client(flags);
        assert_eq!(
            old.rpc(
                "tools/call",
                json!({"name":"taktvale_project_write","arguments":{"request":req}})
            )["error"]["code"],
            -32602
        );
    }
    let flags = ["--project-store", "store", "--allow-project-write", id];
    let mut once = tmp.client(&flags);
    let mut other = req.clone();
    other["through"] = json!(4);
    assert_eq!(
        call(&mut once, "project_write", &other)["reason"],
        "approval_mismatch"
    );
    assert_eq!(
        call(&mut once, "project_write", &req)["error"]["code"],
        "write_denied"
    );
    assert_eq!(Log::open(&path).unwrap().boundary(), 0);
    let mut live = tmp.client(&flags);
    live.send(&json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"taktvale_project_write","arguments":{"request":req}}}).to_string());
    assert_eq!(call(&mut live, "project_recover", &req), plan);
    let applied = call(&mut live, "project_write", &req);
    assert_eq!(applied["outcome"], "applied");
    assert_eq!(applied["selected"], plan["target"]);
    assert_eq!(
        call(&mut live, "project_write", &req)["error"]["code"],
        "write_denied"
    );
    assert_eq!(
        call(&mut tmp.client(&flags), "project_write", &req)["reason"],
        "stale_position"
    );
    let confirmed = recover(&path, &req);
    assert_eq!(confirmed["outcome"], "selected");
    assert_eq!(confirmed["requester"], "unknown");
    assert!(confirmed.get("approval").is_none());
    assert_eq!(confirmed["selected"], applied["selected"]);
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn a_single_client_compares_both_writers_to_the_existing_replay_views() {
    let tmp = Root::new("project-comparison");
    for (game, end) in [("alder-reach", 64), ("emberford", 32)] {
        let path = tmp.0.join(game);
        if game == "alder-reach" {
            village(&path);
        } else {
            expedition(&path);
        }
        let req = request(game, 0, end);
        let mut reader = tmp.client(&["--project-store", game]);
        let proposal = call(&mut reader, "project_recover", &req);
        assert_eq!(proposal, recover(&path, &req));
        let expected = invoke(
            &["project", "inspect", &end.to_string()],
            sample_request(game).to_string().as_bytes(),
            0,
        );
        for key in ["state", "trace"] {
            assert_eq!(proposal["target"][key], expected["observed"][key]);
        }
        assert_eq!(proposal["revision"], expected["observed"]["revision"]);
        let approval = proposal["approval"].as_str().unwrap();
        let applied = write(&path, &req, approval, 0);
        assert_eq!(applied["outcome"], "applied");
        assert_eq!(applied["selected"], proposal["target"]);
        let confirmed = call(&mut reader, "project_recover", &req);
        assert_eq!(confirmed, recover(&path, &req));
        assert_eq!(confirmed["selected"], applied["selected"]);
        assert_eq!(write(&path, &req, approval, 4)["reason"], "stale_position");
        if game == "alder-reach" {
            let effects = &proposal["effects"];
            assert_eq!(effects, &applied["effects"]);
            assert_eq!(effects["statuses"].as_array().unwrap().len(), 64);
            let acks = effects["acknowledgements"].as_array().unwrap();
            assert_eq!(acks.len(), 29);
            assert_eq!(
                confirmed["selected"]["tip"],
                Store::open(&path).unwrap().tip()
            );
        }
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn only_a_host_chosen_existing_tree_is_read_and_invalid_requests_never_publish() {
    let tmp = Root::new("project-invalid");
    let mut client = tmp.client(&["--project-store", "store"]);
    let valid = request("emberford", 0, 1);
    let unavailable = call(&mut client, "project_recover", &valid);
    assert_eq!(unavailable["outcome"], "unavailable");
    assert!(tmp.0.read_dir().unwrap().next().is_none());
    let path = tmp.0.join("store");
    expedition(&path);
    let id = recover(&path, &valid)["approval"]
        .as_str()
        .unwrap()
        .to_owned();
    for (key, value) in [
        ("from", json!(2)),
        ("through", json!(-1)),
        ("through", json!(36_001)),
        ("through", json!("1")),
        ("expected", json!({"sample":true})),
        ("path", json!("../other")),
        ("grant", json!(id)),
        ("version", json!(2)),
        ("game", json!("unsupported")),
    ] {
        let mut bad = valid.clone();
        bad[key] = value;
        assert_eq!(write(&path, &bad, &id, 2)["status"], "invalid");
        assert_eq!(
            call(&mut client, "project_recover", &bad)["status"],
            "invalid"
        );
    }
    let duplicate = valid
        .to_string()
        .replace("\"through\":1", "\"through\":1,\"through\":1");
    assert_eq!(
        invoke_in(
            &["project", "write", "store", &id],
            duplicate.as_bytes(),
            2,
            Some(&tmp.0)
        )["error"]["code"],
        "invalid_project_request"
    );
    client.send(&format!(r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"taktvale_project_recover","arguments":{{"request":{duplicate}}}}}}}"#));
    assert_eq!(client.read()["error"]["code"], -32700);
    let lock = Log::open(&path).unwrap();
    assert_eq!(write(&path, &valid, &id, 5)["reason"], "store_busy");
    assert_eq!(
        call(&mut client, "project_recover", &valid)["reason"],
        "store_busy"
    );
    assert_eq!(lock.boundary(), 0);
    drop(lock);
    fs::write(path.join("world.tvw"), b"torn").unwrap();
    assert_eq!(write(&path, &valid, &id, 5)["reason"], "store_invalid");
    assert_eq!(fs::read(path.join("world.tvw")).unwrap(), b"torn");
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn placed_saves_survive_cli_and_mcp_and_an_unverified_suffix_never_writes() {
    let tmp = Root::new("project-clock");
    let path = tmp.0.join("placed");
    let place = |at: &str| {
        let save = invoke(&["frontier", "checkpoint", at, "--sample"], &[], 0)["save"].take();
        let input = json!({"expedition":save,"anchor":{"region":[-1,0,33],"local":[9,42,17]},
            "first_tick":(u64::MAX-8).to_string()});
        invoke(
            &["frontier", "world", "checkpoint"],
            input.to_string().as_bytes(),
            0,
        )["world_save"]
            .take()
    };
    let start = Recording::read(place("0").to_string().as_bytes()).unwrap();
    drop(start.restore().unwrap().create(&path).unwrap());
    let world = place("8");
    let mut req = request("emberford", 0, 8);
    req["observed"] = json!({"world_save":world});
    let proposal = recover(&path, &req);
    let id = proposal["approval"].as_str().unwrap();
    assert_eq!(
        proposal["target"]["native"]["placement"]["world_tick"],
        u64::MAX.to_string()
    );
    let mut bad = req.clone();
    bad["through"] = json!(1);
    bad["observed"] = json!({"save":world["expedition"]});
    assert_eq!(write(&path, &bad, id, 4)["reason"], "start_mismatch");
    bad["observed"]["save"]["trace"] = json!("0".repeat(64));
    assert_eq!(
        write(&path, &bad, id, 2)["error"]["code"],
        "replay_diverged"
    );
    let mut client = tmp.client(&["--project-store", "placed", "--allow-project-write", id]);
    let applied = call(&mut client, "project_write", &req);
    assert_eq!(applied["selected"], proposal["target"]);
    assert_eq!(json!(Log::open(&path).unwrap().recording().unwrap()), world);
    assert_eq!(
        recover(&path, &req),
        call(&mut client, "project_recover", &req)
    );
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn a_lost_write_reply_is_resolved_by_recovery_without_repeating_the_write() {
    let tmp = Root::new("project-reply");
    for game in ["emberford", "alder-reach"] {
        let path = tmp.0.join(game);
        if game == "emberford" {
            expedition(&path);
        } else {
            village(&path);
        }
        let req = request(game, 0, 3);
        let preview = recover(&path, &req);
        let grant = preview["approval"].as_str().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_taktvale"))
            .current_dir(&tmp.0)
            .args(["project", "write", game, grant])
            .stdout(Stdio::piped())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take().unwrap());
        child
            .stdin
            .take()
            .unwrap()
            .write_all(req.to_string().as_bytes())
            .unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(1));
        let actual = recover(&path, &req);
        assert_eq!(actual["outcome"], "selected");
        assert_eq!(actual["selected"], preview["target"]);
        assert_eq!(actual["requester"], "unknown");
        assert_eq!(write(&path, &req, grant, 4)["reason"], "stale_position");
        assert_eq!(recover(&path, &req), actual);
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn missing_prefixes_under_both_rules_return_the_first_unavailable_boundary() {
    let tmp = Root::new("project-short");
    let mut client = tmp.client(&["--project-store", "store"]);
    let save = invoke(&["frontier", "checkpoint", "1", "--sample"], &[], 0)["save"].take();
    let mut plan = Plan::read(taktvale_settlement::SAMPLE.as_bytes()).unwrap();
    plan.inputs.truncate(1);
    for (game, observed) in [
        ("emberford", json!({"save":save})),
        ("alder-reach", json!({"plan":plan})),
    ] {
        let mut req = request(game, 0, 3);
        req["observed"] = observed;
        let cli = invoke_in(
            &["project", "recover", "store"],
            req.to_string().as_bytes(),
            5,
            Some(&tmp.0),
        );
        assert_eq!(cli, call(&mut client, "project_recover", &req));
        assert_eq!(cli["status"], "incomplete");
        assert_eq!(cli["error"]["code"], "prefix_unavailable");
        assert_eq!(
            cli["error"]["detail"],
            json!({"boundary":2,"side":"observed"})
        );
    }
    assert!(!tmp.0.join("store").exists());
}

#[test]
fn paged_previews_list_every_repeated_acknowledgement() {
    let tmp = Root::new("project-paged");
    let path = tmp.0.join("store");
    let mut plan = village(&path);
    plan.inputs.truncate(36);
    let ack = plan.inputs[35];
    plan.inputs.extend(std::iter::repeat_n(ack, 600));
    let mut req = request("alder-reach", 0, plan.inputs.len() as u32);
    req["observed"] = json!({"plan":plan});
    let mut client = tmp.client(&["--project-store", "store"]);
    let first = client.call("project_recover", json!({"request":req}));
    assert!(first.get("page").is_some());
    let preview = paging::assemble(first, |args| Ok(client.call("page", args))).unwrap();
    assert_eq!(preview, recover(&path, &req));
    let acks = preview["effects"]["acknowledgements"].as_array().unwrap();
    assert_eq!(acks.len(), 601);
    assert!(acks.iter().all(|ack| ack["key"] == acks[0]["key"]));
    assert_eq!(Store::open(&path).unwrap().cursor(), 0);
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn store_flags_cannot_mix_authorities_or_use_malformed_grants() {
    for options in [
        &["--allow-project-write", "bad"][..],
        &["--projects"],
        &["--allow-save", "abc"],
    ] {
        let reply = Command::new(env!("CARGO_BIN_EXE_taktvale"))
            .args(["mcp", "--project-store", "store"])
            .args(options)
            .output()
            .unwrap();
        assert_eq!(reply.status.code(), Some(2));
        assert!(reply.stdout.is_empty());
        assert!(
            String::from_utf8(reply.stderr)
                .unwrap()
                .contains("--allow-project-write ID")
        );
    }
}

#[test]
fn a_failed_write_uses_up_its_grant_and_leaves_the_old_history() {
    let tmp = Root::new("project-interrupted");
    let path = tmp.0.join("store");
    village(&path);
    let blocked = path.join("staging.tmp");
    fs::create_dir(&blocked).unwrap();
    let req = request("alder-reach", 0, 35);
    let proposal = recover(&path, &req);
    let id = proposal["approval"].as_str().unwrap();
    let mut client = tmp.client(&["--project-store", "store", "--allow-project-write", id]);
    let stopped = call(&mut client, "project_write", &req);
    assert_eq!(stopped["status"], "incomplete");
    assert_eq!(stopped["outcome"], "uncertain");
    assert_eq!(stopped["reason"], "store_denied");
    for key in ["selected", "effects", "approval"] {
        assert!(stopped.get(key).is_none());
    }
    assert_eq!(
        call(&mut client, "project_write", &req)["error"]["code"],
        "write_denied"
    );
    assert_eq!(call(&mut client, "project_recover", &req), proposal);
    fs::remove_dir(&blocked).unwrap();
    let end = write(&path, &req, id, 0);
    assert_eq!(end["selected"], proposal["target"]);
    assert_eq!(recover(&path, &req)["outcome"], "selected");
    fs::remove_dir_all(&path).unwrap();
}
