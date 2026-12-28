#[path = "mcp/projects.rs"]
mod projects;

use super::{
    Command, Stdio, Value, Write, compare, failing_case, golden, invoke, invoke_in, json, sample,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, ChildStdout},
};

struct Client {
    server: Child,
    replies: BufReader<ChildStdout>,
    serial: u32,
    wire_bytes: usize,
}

fn init() -> Value {
    json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}})
}

impl Client {
    fn start(flags: &[&str], project: Option<&Path>) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_taktvale"));
        if let Some(dir) = project {
            cmd.current_dir(dir);
        }
        let mut server = cmd
            .arg("mcp")
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let replies = BufReader::new(server.stdout.take().unwrap());
        Self {
            server,
            replies,
            serial: 0,
            wire_bytes: 0,
        }
    }

    fn ready(flags: &[&str], project: Option<&Path>) -> Self {
        let mut client = Self::start(flags, project);
        let result = client.rpc("initialize", init());
        assert_eq!(result["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(result["result"]["capabilities"], json!({"tools":{}}));
        client.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string());
        client
    }

    fn send(&mut self, line: &str) {
        self.wire_bytes += line.len() + 1;
        writeln!(self.server.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.replies.read_line(&mut line).unwrap() > 0);
        self.wire_bytes += line.len();
        assert!(line.len() < 256 * 1024);
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["jsonrpc"], "2.0");
        reply
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.serial += 1;
        let id = format!("request-{}", self.serial);
        self.send(&json!({"jsonrpc":"2.0","method":method,"params":params,"id":id}).to_string());
        let reply = self.read();
        assert_eq!(reply["id"], id);
        reply
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        let reply = self.rpc(
            "tools/call",
            json!({"name":format!("taktvale_{name}"),"arguments":args,"_meta":{"progressToken":0}}),
        );
        let result = &reply["result"];
        let data = &result["structuredContent"];
        assert_eq!(data["api"], 1, "{reply}");
        assert_eq!(
            result["content"],
            json!([{"type":"text","text":data.to_string()}])
        );
        assert_eq!(result["isError"], data["status"] != "ok");
        data.clone()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.server.stdin.take();
        if !std::thread::panicking() {
            assert!(self.replies.fill_buf().unwrap().is_empty());
            assert!(self.server.wait().unwrap().success());
        } else {
            let _ = self.server.kill();
            let _ = self.server.wait();
        }
    }
}

struct Root(PathBuf);
impl Root {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("taktvale-mcp-{label}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn client(&self, flags: &[&str]) -> Client {
        Client::ready(flags, Some(&self.0))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn handshake_discovery_and_framing_recover_after_errors() {
    let mut c = Client::start(&[], None);
    assert_eq!(c.rpc("tools/list", json!({}))["error"]["code"], -32002);
    c.send("{");
    assert_eq!(c.read()["error"]["code"], -32700);
    c.send(&"x".repeat(1_048_600));
    assert_eq!(c.read()["error"]["code"], -32600);
    c.send(r#"{"jsonrpc":"2.0","method":"ping","id":7}"#);
    assert_eq!(c.read(), json!({"jsonrpc":"2.0","id":7,"result":{}}));
    assert_eq!(c.rpc("initialize", json!({}))["error"]["code"], -32602);
    let mut params = init();
    params["protocolVersion"] = json!("unknown");
    assert_eq!(
        c.rpc("initialize", params)["result"]["protocolVersion"],
        "2025-11-25"
    );
    assert_eq!(c.rpc("tools/list", json!({}))["error"]["code"], -32002);
    c.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let list = c.rpc("tools/list", json!({}));
    c.send(&json!({"jsonrpc":"2.0","id":"\0".repeat(1024),"method":"tools/list"}).to_string());
    assert_eq!(c.read()["result"], list["result"]);
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 79);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        assert_eq!(
            tool["annotations"]["readOnlyHint"],
            !matches!(name, "taktvale_save" | "taktvale_windup_apply")
        );
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        if name == "taktvale_room3_place" {
            let schema = &tool["inputSchema"];
            assert_eq!(schema["required"], json!(["x", "y", "z"]));
            let axis = &schema["properties"]["x"];
            assert_eq!(axis["minimum"], -(1_i64 << 49));
            assert_eq!(axis["maximum"], (1_i64 << 49) - 1);
            assert_eq!(schema["properties"]["first_tick"]["type"], "string");
        }
        if name == "taktvale_frontier_compare" {
            let schema = &tool["inputSchema"];
            let pair = &schema["$defs"]["mission"]["properties"]["weapons"]["properties"];
            assert_eq!(pair["light"]["$ref"], "#/$defs/weapon");
            assert_eq!(pair["heavy"], pair["light"]);
            assert_eq!(
                schema["$defs"]["weapon"]["properties"]["path"]["maxItems"],
                64
            );
        }
        if name == "taktvale_frontier_compose" {
            let brief = &tool["inputSchema"]["properties"]["expedition_brief"];
            let item = &brief["properties"]["sheet"]["properties"]["cues"]["items"];
            assert_eq!(
                item["properties"]["stage"]["enum"],
                json!(["encounter", "return"])
            );
            assert_eq!(item["properties"]["slot"]["maximum"], 3);
            assert_eq!(item["additionalProperties"], false);
            let mission = &brief["properties"]["mission"];
            assert_eq!(mission["properties"]["format"]["enum"], json!([1, 2]));
            assert_eq!(
                mission["oneOf"][0]["not"]["required"],
                json!(["deployment"])
            );
            assert_eq!(mission["oneOf"][1]["required"], json!(["deployment"]));
            assert_eq!(
                mission["properties"]["deployment"]["properties"]["supplies"]["properties"]["stone"]
                    ["maximum"],
                99
            );
        }
        if name == "taktvale_crossing_compare" {
            assert_eq!(
                tool["inputSchema"]["properties"]["crossings"]["properties"]["expected"]["$ref"],
                "#/$defs/crossing"
            );
            assert_eq!(
                tool["inputSchema"]["$defs"]["crossing"]["properties"]["players"]["minItems"],
                4
            );
        }
        if name == "taktvale_compare" {
            assert!(tool["inputSchema"]["$defs"]["trace"].is_object());
        }
        if name == "taktvale_run" {
            assert!(tool["inputSchema"]["$defs"]["actor"].is_object());
        }
    }
    assert_eq!(c.rpc("initialize", init())["error"]["code"], -32600);
    assert_eq!(c.rpc("other", json!({}))["error"]["code"], -32601);
    assert_eq!(
        c.rpc("tools/call", json!({"name":"shell"}))["error"]["code"],
        -32602
    );
    assert_eq!(
        c.call("run", json!({"path":"../x"}))["error"]["code"],
        "unknown_argument"
    );
    assert_eq!(
        c.call("inspect", json!({"tick":"--sample"}))["error"]["code"],
        "invalid_argument"
    );
    c.send(r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"taktvale_run","arguments":{"scenario":{"ticks":2,"ticks":1}}}}"#);
    assert_eq!(c.read()["error"]["code"], -32700);
    assert_eq!(c.call("schema", json!({})), invoke(&["schema"], &[], 0));
}

#[test]
fn actions_match_the_cli_including_incomplete_and_failed_results() {
    let mut c = Client::ready(&[], None);
    assert_eq!(c.call("sample", json!({})), invoke(&["sample"], &[], 0));
    assert_eq!(c.call("run", json!({})), golden());
    let session = c.call("session", json!({}));
    assert_eq!(session, invoke(&["session", "--sample"], &[], 0));
    let script: Value = serde_json::from_str(include_str!("../../examples/session.json")).unwrap();
    assert_eq!(c.call("session", json!({"script":script})), session);
    let mut capture = super::session::capture();
    for code in [0, 3, 2] {
        let report = invoke(&["audit"], capture.to_string().as_bytes(), code);
        assert_eq!(c.call("audit", json!({"capture":capture})), report);
        if code == 0 {
            capture["applied"][1]["index"] = json!(0);
        } else {
            capture["slot"] = json!(4);
        }
    }
    let save = c.call("checkpoint", json!({"tick":2}));
    assert_eq!(save, invoke(&["checkpoint", "2", "--sample"], &[], 0));
    assert_eq!(c.call("resume", json!({"save":save})), golden());
    assert_eq!(
        c.call("inspect", json!({"tick":3,"scenario":sample()})),
        invoke(&["inspect", "3", "--sample"], &[], 0)
    );
    let failed = c.call("run", json!({"scenario":failing_case()}));
    assert_eq!(
        failed,
        invoke(&["run"], failing_case().to_string().as_bytes(), 3)
    );
    assert_eq!(
        c.call(
            "compare",
            json!({"pair":{"expected":golden(),"observed":failed}})
        ),
        compare(&golden(), &failed, 0)
    );
    let solution = c.call("playtest", json!({}));
    assert_eq!(solution, invoke(&["playtest", "--sample"], &[], 0));
    assert_eq!(
        invoke(&["run"], solution["scenario"].to_string().as_bytes(), 0),
        solution["trace"]
    );
    assert_eq!(
        c.call("playtest", json!({"limit":1})),
        invoke(&["playtest", "1", "--sample"], &[], 5)
    );
    for invalid in [json!([]), json!({"goals":[]})] {
        assert_eq!(
            c.call("run", json!({"scenario":invalid})),
            invoke(&["run"], invalid.to_string().as_bytes(), 2)
        );
    }
    let mut empty = sample();
    empty["goals"] = json!([]);
    assert_eq!(
        c.call("playtest", json!({"scenario":empty})),
        invoke(&["playtest"], empty.to_string().as_bytes(), 2)
    );
}

fn reassemble(c: &mut Client, mut result: Value) -> (Value, String) {
    let revision = result["page"]["revision"].clone();
    let mut data = String::new();
    loop {
        let p = &result["page"];
        assert_eq!(p["offset"], data.len());
        assert_eq!(p["revision"], revision);
        let fragment = p["json"].as_str().unwrap();
        assert!(!fragment.is_empty() && fragment.len() <= 16384);
        data.push_str(fragment);
        if p["next_offset"].is_null() {
            assert_eq!(p["truncated"], false);
            assert_eq!(p["total_bytes"], data.len());
            break;
        }
        assert_eq!(p["truncated"], true);
        assert_eq!(p["next_offset"], data.len());
        result = c.call("page", json!({"revision":revision,"offset":data.len()}));
    }
    assert!(data.len() > 16384);
    assert_eq!(revision, format!("{:x}", Sha256::digest(data.as_bytes())));
    (revision, data)
}

#[test]
fn reassembles_pages_and_refuses_replaced_snapshots() {
    let mut c = Client::ready(&[], None);
    let mut case = sample();
    case["ticks"] = json!(64);
    let result = c.call("run", json!({"scenario":case}));
    let (revision, data) = reassemble(&mut c, result);
    assert_eq!(
        data,
        invoke(&["run"], case.to_string().as_bytes(), 0).to_string()
    );
    assert_eq!(
        c.call("page", json!({"revision":revision,"offset":data.len()}))["error"]["code"],
        "invalid_page"
    );
    case["goals"][0]["hp"] = json!(4);
    let other = c.call("run", json!({"scenario":case}));
    assert_eq!(other["status"], "failed");
    assert_ne!(other["page"]["revision"], revision);
    let stale = c.call("page", json!({"revision":revision,"offset":0}));
    assert_eq!(stale["status"], "refused");
    assert_eq!(stale["error"]["code"], "stale_page");
}

#[test]
fn artifact_access_is_scoped_to_one_reviewed_report() {
    let root = Root::new("save");
    let mut c = root.client(&[]);
    let report = c.call("reduce", json!({"scenario":failing_case(),"limit":4}));
    assert_eq!(
        report,
        invoke(&["reduce", "4"], failing_case().to_string().as_bytes(), 0)
    );
    let id = report["id"].as_str().unwrap();
    let save = json!({"id":id,"report":report});
    let denied = c.call("save", save.clone());
    assert_eq!(denied["error"]["code"], "write_denied");
    assert_eq!(
        denied,
        invoke_in(&["--read-only", "save", id], &[], 4, Some(&root.0))
    );
    assert_eq!(
        c.call("replay", json!({"id":"../outside"})),
        invoke_in(&["replay", "../outside"], &[], 4, Some(&root.0))
    );
    let mut writer = root.client(&["--allow-save", id]);
    let mut changed = save.clone();
    changed["report"]["artifact"]["original"]["goals"][0]["hp"] = json!(9);
    assert_eq!(
        writer.call("save", changed)["error"]["code"],
        "artifact_mismatch"
    );
    writer.send(&json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"taktvale_save","arguments":save}}).to_string());
    assert_eq!(writer.rpc("ping", json!({}))["result"], json!({}));
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    let saved = writer.call("save", save.clone());
    assert_eq!(saved["status"], "ok");
    assert_eq!(
        writer.call("save", save)["error"]["code"],
        "artifact_exists"
    );
    for original in [false, true] {
        let mut cli = vec!["replay", id];
        if original {
            cli.push("--original");
        }
        assert_eq!(
            c.call("replay", json!({"id":id,"original":original})),
            invoke_in(&cli, &[], 3, Some(&root.0))
        );
    }
    fs::remove_file(root.0.join(format!("taktvale-{id}.json"))).unwrap();
}

#[test]
fn edits_and_undo_need_separate_host_grants_and_current_revisions() {
    let root = Root::new("apply");
    let mut c = root.client(&[]);
    let base = c.call("windup_show", json!({}));
    assert_eq!(base, invoke_in(&["windup", "show"], &[], 0, Some(&root.0)));
    let preview = c.call("windup_preview", json!({"actor":"editor","ticks":2}));
    assert_eq!(
        preview,
        invoke_in(&["windup", "preview", "editor", "2"], &[], 0, Some(&root.0))
    );
    let id = preview["id"].as_str().unwrap();
    let apply = json!({"id":id,"preview":preview});
    let denied = c.call("windup_apply", apply.clone());
    assert_eq!(
        denied,
        invoke_in(
            &["--read-only", "windup", "apply", id],
            &[],
            4,
            Some(&root.0)
        )
    );
    assert_eq!(
        root.client(&["--allow-save", id])
            .call("windup_apply", apply.clone()),
        denied
    );
    let mut editor = root.client(&["--allow-apply", id]);
    let mut changed = apply.clone();
    changed["preview"]["change"]["to"] = json!(4);
    assert_eq!(
        editor.call("windup_apply", changed)["error"]["code"],
        "preview_mismatch"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    let commit = editor.call("windup_apply", apply.clone());
    assert_eq!(commit["revision"], id);
    assert_eq!(
        editor.call("windup_apply", apply)["error"]["code"],
        "revision_conflict"
    );
    assert_eq!(
        c.call("windup_run", json!({})),
        invoke_in(&["windup", "run"], &[], 3, Some(&root.0))
    );
    let inverse = c.call("windup_undo", json!({"actor":"reviewer","revision":id}));
    assert_eq!(
        inverse,
        invoke_in(&["windup", "undo", "reviewer", id], &[], 0, Some(&root.0))
    );
    let undo_id = inverse["id"].as_str().unwrap();
    let undo = json!({"id":undo_id,"preview":inverse});
    assert_eq!(editor.call("windup_apply", undo.clone()), denied);
    let restored = root
        .client(&["--allow-apply", undo_id])
        .call("windup_apply", undo);
    assert_eq!(restored["version"], base["version"]);
    assert_eq!(c.call("windup_run", json!({})), golden());
    assert_eq!(
        c.call("windup_run", json!({"version":commit["version"]})),
        invoke_in(
            &["windup", "run", commit["version"].as_str().unwrap()],
            &[],
            3,
            Some(&root.0)
        )
    );
    for i in 1..=2 {
        fs::remove_file(root.0.join(format!("taktvale-windup-{i:02}.json"))).unwrap();
    }
}

#[test]
fn bad_startup_permissions_and_unterminated_writes_fail_closed() {
    for flags in [
        vec!["--allow-save", "../foo"],
        vec!["--allow-apply"],
        vec!["--write"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale"))
            .arg("mcp")
            .args(flags)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    let root = Root::new("partial");
    let preview = root
        .client(&[])
        .call("windup_preview", json!({"actor":"tester","ticks":3}));
    let id = preview["id"].as_str().unwrap();
    let mut c = root.client(&["--allow-apply", id]);
    let message = json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{
        "name":"taktvale_windup_apply","arguments":{"id":id,"preview":preview}
    }});
    let mut invalid = message.clone();
    invalid["result"] = json!({});
    c.send(&invalid.to_string());
    assert_eq!(c.read()["error"]["code"], -32600);
    write!(c.server.stdin.take().unwrap(), "{message}").unwrap();
    assert_eq!(c.read()["error"]["code"], -32700);
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn linked_history_cannot_read_outside_the_project() {
    let root = Root::new("linked");
    let external = Root::new("other");
    let path = root.0.join("taktvale-windup-01.json");
    let outside = external.0.join("other.json");
    fs::write(&outside, b"{}").unwrap();
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    let denied = root.client(&[]).call("windup_show", json!({}));
    assert_eq!(denied["error"]["code"], "storage_denied");
    assert_eq!(
        denied,
        invoke_in(&["windup", "show"], &[], 4, Some(&root.0))
    );
    fs::remove_file(path).unwrap();
    fs::remove_file(outside).unwrap();
}

#[test]
fn room3_uses_the_same_bounded_read_only_routes() {
    let mut c = Client::ready(&[], None);
    let mut scene = super::room3::scene();
    for op in ["schema", "sample"] {
        assert_eq!(
            c.call(&format!("room3_{op}"), json!({})),
            invoke(&["room3", op], &[], 0)
        );
    }
    assert_eq!(
        c.call(
            "room3_place",
            json!({"x":-1,"y":0,"z":1,"first_tick":"4294967294"})
        ),
        invoke(
            &["room3", "place", "-1", "0", "1", "4294967294", "--sample"],
            &[],
            0
        )
    );
    let placed = c.call("room3_place", json!({"x":-1,"y":0,"z":1,"scene":scene}));
    assert_eq!(
        placed,
        invoke(
            &["room3", "place", "-1", "0", "1"],
            scene.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(
        placed["world"]["translation_units"],
        json!([20479, 0, -32767])
    );
    assert_eq!(placed["world"]["end_tick"], "306");
    for (args, code) in [
        (json!({"x":0,"y":0}), "missing_argument"),
        (json!({"x":0.5,"y":0,"z":0}), "invalid_argument"),
        (
            json!({"x":0,"y":0,"z":0,"first_tick":123}),
            "invalid_argument",
        ),
        (
            json!({"x":0,"y":0,"z":0,"first_tick":"--sample","scene":scene}),
            "invalid_world_tick",
        ),
        (
            json!({"x":0,"y":0,"z":0,"first_tick":"18446744073709551615"}),
            "tick_overflow",
        ),
        (
            json!({"x":0,"y":0,"z":0,"file":"outside"}),
            "unknown_argument",
        ),
    ] {
        assert_eq!(c.call("room3_place", args)["error"]["code"], code);
    }
    assert_eq!(
        c.call("room3_run", json!({})),
        invoke(&["room3", "run", "--sample"], &[], 0)
    );
    assert_eq!(
        c.call("room3_inspect", json!({"scene":scene,"tick":134})),
        invoke(&["room3", "inspect", "134", "--sample"], &[], 0)
    );
    let expected = scene.clone();
    scene["route"][2]["jump"] = json!(false);
    assert_eq!(
        c.call("room3_run", json!({"scene":scene})),
        invoke(&["room3", "run"], scene.to_string().as_bytes(), 3)
    );
    let pair = json!({"expected":expected,"observed":scene});
    assert_eq!(
        c.call("room3_compare", json!({"scenes":pair})),
        invoke(&["room3", "compare"], pair.to_string().as_bytes(), 3)
    );
    scene["spawn"] = json!([0, 0, 0]);
    assert_eq!(
        c.call("room3_run", json!({"scene":scene})),
        invoke(&["room3", "run"], scene.to_string().as_bytes(), 2)
    );
    assert_eq!(
        c.call("room3_run", json!({"file":"forbidden"}))["error"]["code"],
        "unknown_argument"
    );
}

#[test]
fn hunt_explains_the_same_windows_in_both_interfaces() {
    let mut c = Client::ready(&[], None);
    for op in ["schema", "sample"] {
        assert_eq!(
            c.call(&format!("hunt_{op}"), json!({})),
            invoke(&["hunt", op], &[], 0)
        );
    }
    let mut scene = c.call("hunt_sample", json!({}))["encounter"].clone();
    let run = invoke(&["hunt", "run", "--sample"], &[], 0);
    assert_eq!(c.call("hunt_run", json!({"encounter":scene})), run);
    let shot = c.call("hunt_inspect", json!({"tick":63}));
    assert_eq!(shot, invoke(&["hunt", "inspect", "63", "--sample"], &[], 0));
    assert_eq!(shot["checks"][0]["result"], "miss");
    assert_eq!(shot["checks"][1]["distance_squared"], 101309940);
    assert_eq!(shot["events"]["strikes"][0]["zone"], "shell");
    let next = c.call("hunt_inspect", json!({"tick":64}));
    assert_eq!(next["checks"][1]["result"], "already_hit");
    let profile = c.call("hunt_profile", json!({}));
    assert_eq!(profile["matches"], true);
    assert_eq!(profile["instrumented_trace"], run["trace"]);
    assert_eq!(profile["profile"]["slowest"].as_array().unwrap().len(), 16);
    assert_eq!(
        c.call("hunt_inspect", json!({"tick":3600})),
        invoke(&["hunt", "inspect", "3600", "--sample"], &[], 2)
    );
    scene["ticks"] = json!(40);
    scene["offline"] = json!([]);
    for code in [5, 2] {
        assert_eq!(
            c.call("hunt_run", json!({"encounter":scene})),
            invoke(&["hunt", "run"], scene.to_string().as_bytes(), code)
        );
        scene["weapons"]["light"]["path"][0][0] = json!(2);
    }
    assert_eq!(
        c.call("hunt_run", json!({"path":"x"}))["error"]["code"],
        "unknown_argument"
    );
}

#[test]
fn hunt_reports_each_committed_phase_through_both_interfaces() {
    let mut c = Client::ready(&[], None);
    let mut scene = c.call("hunt_sample", json!({}))["encounter"].clone();
    scene["rules"] = json!(3);
    scene["boss"]["phases"] = json!({
        "opening":[0,1], "shifts":[{"at_hp":1800,"cycle":[2,0,1]},{"at_hp":800,"cycle":[1,2,1]}]
    });
    let schema = c.call("hunt_schema", json!({}));
    assert_eq!(
        schema["schema"]["properties"]["boss"]["properties"]["phases"]["properties"]["shifts"]["maxItems"],
        4
    );
    let run = invoke(&["hunt", "run"], scene.to_string().as_bytes(), 0);
    assert_eq!(c.call("hunt_run", json!({"encounter":scene})), run);
    assert_eq!(run["summary"]["first_defeat"], 2216);
    for (phase, tick, hp, slot, kind) in [
        (0, 52, 2600, 0, "sweep"),
        (1, 657, 1719, 2, "ripple"),
        (2, 1550, 741, 1, "crash"),
    ] {
        let row = &run["summary"]["phases"][phase];
        assert_eq!(row["first_tick"], tick);
        assert_eq!(row["phase"], phase);
        assert_eq!(row["first_slot"], slot);
        let inspect = c.call("hunt_inspect", json!({"encounter":scene,"tick":tick}));
        assert_eq!(
            inspect,
            invoke(
                &["hunt", "inspect", &tick.to_string()],
                scene.to_string().as_bytes(),
                0
            )
        );
        assert_eq!(inspect["before"]["boss"]["hp"], hp);
        assert_eq!(
            inspect["after"]["boss"]["rotation"],
            json!({"phase":phase,"turn":0,"since":tick,"entry_hp":hp})
        );
        assert_eq!(inspect["move"]["kind"], kind);
    }
    let profile = c.call("hunt_profile", json!({"encounter":scene}));
    assert_eq!(profile["matches"], true);
    assert_eq!(profile["trace"], run["trace"]);
    scene["boss"]["phases"]["shifts"][0]["cycle"][0] = json!(3);
    let failure = c.call("hunt_run", json!({"encounter":scene}));
    assert_eq!(failure["error"]["code"], "invalid_move_cycle");
    assert_eq!(
        failure,
        invoke(&["hunt", "run"], scene.to_string().as_bytes(), 2)
    );
}

#[test]
fn camp_replays_the_same_border_and_retries_through_both_interfaces() {
    let mut c = Client::ready(&[], None);
    for op in ["schema", "sample"] {
        assert_eq!(
            c.call(&format!("camp_{op}"), json!({})),
            invoke(&["camp", op], &[], 0)
        );
    }
    let mut plan = c.call("camp_sample", json!({}))["plan"].clone();
    let run = invoke(&["camp", "run", "--sample"], &[], 0);
    assert_eq!(c.call("camp_run", json!({"plan":plan})), run);
    assert_eq!(run["summary"]["crossings"], 4);
    assert_eq!(run["summary"]["committed"], 29);
    assert_eq!(run["final"]["ledger"]["balanced"], true);
    assert_eq!(
        run["trace"],
        "05e39570540e8723d5b4a9c141c276e3753689cc242cc901e2ecb06f12355ffd"
    );
    assert_eq!(
        run["final"]["state"],
        "08f60fe3e2f124824b28ae567f34e7a4861a8e9c70c2b9cd76dd5dedb678154a"
    );
    let move_at = c.call("camp_inspect", json!({"index":8}));
    assert_eq!(
        move_at,
        invoke(&["camp", "inspect", "8", "--sample"], &[], 0)
    );
    assert_eq!(move_at["before"]["player_chunks"][0], 0);
    assert_eq!(move_at["after"]["player_chunks"][0], 1);
    assert_eq!(move_at["reply"]["receipts"][0]["tick"], 125);
    assert_eq!(
        c.call("camp_inspect", json!({"index":64})),
        invoke(&["camp", "inspect", "64", "--sample"], &[], 2)
    );
    plan["map"]["sources"][2]["period"] = json!(0);
    assert_eq!(
        c.call("camp_run", json!({"plan":plan})),
        invoke(&["camp", "run"], plan.to_string().as_bytes(), 2)
    );
    assert_eq!(
        c.call("camp_run", json!({"file":"x"}))["error"]["code"],
        "unknown_argument"
    );
}

#[test]
fn inspect_a_wildlife_region_and_reject_a_conflicting_revision() {
    let mut c = Client::ready(&[], None);
    let schema = c.call("wilds_schema", json!({}));
    assert_eq!(schema, invoke(&["wilds", "schema"], &[], 0));
    let sample = c.call("wilds_sample", json!({}));
    assert_eq!(sample, invoke(&["wilds", "sample"], &[], 0));
    let mut q = sample["query"].clone();
    let mut check = |q: &Value, status| {
        let v = c.call("wilds_query", json!({"query":q}));
        assert_eq!(
            v,
            invoke(&["wilds", "query"], q.to_string().as_bytes(), status)
        );
        v
    };
    let first = check(&q, 0);
    assert_eq!(first["metrics"]["copied_bodies"], 25);
    q["since"] = first["revision"].clone();
    q["tick"] = json!(1);
    let delta = check(&q, 0);
    assert_eq!(delta["removed"], json!([1]));
    assert_eq!(delta["metrics"]["returned_bytes"], delta.to_string().len());
    q["region"] = json!([0, 0]);
    assert_eq!(check(&q, 4)["error"]["code"], "revision_conflict");
    q["region"] = json!([4, 4]);
    assert_eq!(check(&q, 2)["error"]["code"], "inactive_region");
    q["region"] = json!([-1, 0]);
    q["max_bytes"] = json!(512);
    assert_eq!(check(&q, 2)["error"]["code"], "reply_limit");
    let mut p = sample["world"].clone();
    p["ticks"] = json!(1);
    for path in p["paths"].as_array_mut().unwrap() {
        path["legs"] = json!([{"ticks":1,"step":[0,0]}]);
    }
    assert_eq!(
        c.call("wilds_run", json!({"world":p})),
        invoke(&["wilds", "run"], p.to_string().as_bytes(), 0)
    );
    assert_eq!(
        c.call("wilds_query", json!({"query":q,"file":"extra"}))["error"]["code"],
        "unknown_argument"
    );
}

#[test]
fn locate_the_next_carriers_without_exposing_a_save_path() {
    let root = Root::new("cell-receipts");
    let mut c = root.client(&[]);
    let schema = c.call("crossing_schema", json!({}));
    assert_eq!(
        schema["handoff_fields"],
        json!({"placement":"placement_schema","recording":["schema","take_schema"]})
    );
    assert_eq!(
        schema["placement_schema"]["properties"]["cell_metres"]["enum"],
        json!([1, 2, 4, 8, 16])
    );
    let start = c.call("crossing_handoff", json!({"tick":0}));
    assert_eq!(start["index"]["first_loaded"], 57);
    assert_eq!(start["index"]["transfers"], 13);
    let full = c.call("crossing_handoff", json!({"tick":57}));
    assert_eq!(
        full,
        invoke(
            &["--read-only", "crossing", "handoff", "57", "--sample"],
            &[],
            0
        )
    );
    assert_eq!(full["moved"], json!([1, 3]));
    assert_eq!(full["after"]["world_tick"], "9007199254741048");
    let mut placement: Value =
        serde_json::from_slice(taktvale_action::crossing::ownership::PLACEMENT).unwrap();
    let plan = c.call("crossing_sample", json!({"variant":"cedar"}))["crossing"].clone();
    let take = c.call("crossing_record", json!({"crossing":plan,"tick":58}))["take"].clone();
    let mut q = json!({"recording":plan,"placement":placement});
    let lookup = |client: &mut Client, tick: u32, q: &Value| {
        client.call(
            "crossing_handoff",
            json!({"tick":tick,"crossing_handoff":q}),
        )
    };
    assert_eq!(full, lookup(&mut c, 57, &q));
    q["recording"] = take;
    let prefix = lookup(&mut c, 57, &q);
    assert_eq!(
        prefix,
        invoke(
            &["--read-only", "crossing", "handoff", "57"],
            q.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(prefix["end"], 58);
    assert!(prefix["index"]["next"].is_null());
    assert_eq!(prefix["after"]["residents"], full["after"]["residents"]);
    assert_ne!(prefix["source"], full["source"]);
    assert_eq!(lookup(&mut c, 58, &q)["error"]["code"], "invalid_tick");
    assert_eq!(
        c.call("crossing_handoff", json!({"tick":0,"file":"x"}))["error"]["code"],
        "unknown_argument"
    );
    placement["first_tick"] = json!("17");
    q["placement"] = placement;
    let moved = lookup(&mut c, 57, &q);
    assert_eq!(moved["after"]["world_tick"], "75");
    assert_eq!(prefix["crossing_trace"], moved["crossing_trace"]);
    q["recording"]["inputs"][8][0] = json!("wait");
    assert_eq!(
        lookup(&mut c, 57, &q)["error"]["code"],
        "invalid_crossing_handoff"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn audit_a_guide_and_a_recorded_prefix_without_files() {
    let root = Root::new("mission-audits");
    let mut c = root.client(&[]);
    let ok = c.call("crossing_audit", json!({}));
    assert_eq!(
        ok,
        invoke(&["--read-only", "crossing", "audit", "--sample"], &[], 0)
    );
    assert_eq!(ok["success"], true);
    let example = c.call("crossing_sample", json!({"variant":"frostbank"}));
    assert_eq!(
        example,
        invoke(&["crossing", "sample", "frostbank"], &[], 0)
    );
    let mut plan = example["crossing"].clone();
    plan["orders"][7]["tick"] = json!(135);
    let failed = c.call("crossing_audit", json!({"crossing":plan}));
    assert_eq!(
        failed,
        invoke(&["crossing", "audit"], plan.to_string().as_bytes(), 5)
    );
    assert_eq!(failed["complete"], true);
    assert_eq!(failed["audit"]["exposures"][0]["tick"], 134);
    let mut take = c.call("crossing_record", json!({"crossing":plan,"tick":110}))["take"].clone();
    let prefix = c.call("crossing_audit_take", json!({"crossing_take":take}));
    assert_eq!(
        prefix,
        invoke(
            &["crossing", "audit", "take"],
            take.to_string().as_bytes(),
            5
        )
    );
    assert_eq!(prefix["complete"], false);
    assert_eq!(prefix["audit"]["source"], "take");
    assert_eq!(prefix["audit"]["checked"], 110);
    assert_eq!(prefix["audit"]["exposures"], json!([]));
    take["inputs"][8][0] = json!("wait");
    assert_eq!(
        c.call("crossing_audit_take", json!({"crossing_take":take}))["error"]["code"],
        "invalid_crossing_take"
    );
    assert_eq!(
        c.call("crossing_audit", json!({"file":"a.json"}))["error"]["code"],
        "unknown_argument"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn survey_matches_the_cli_and_preserves_positions_across_prefixes() {
    let root = Root::new("mission-survey");
    let mut c = root.client(&[]);
    let sample = c.call("crossing_survey", json!({"tick":0}));
    assert_eq!(
        sample,
        invoke(
            &["--read-only", "crossing", "survey", "0", "--sample"],
            &[],
            0
        )
    );
    assert_eq!(sample["survey"]["fox"][0]["boundary"], 0);
    let mut plan = c.call("crossing_sample", json!({"variant":"frostbank"}))["crossing"].clone();
    plan["orders"][7]["tick"] = json!(135);
    let guide = c.call("crossing_survey", json!({"tick":186,"crossing":plan}));
    assert_eq!(
        guide,
        invoke(
            &["crossing", "survey", "186"],
            plan.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(guide["success"], false);
    assert_eq!(
        guide["survey"]["seats"][0]["first_exposure"]["boundary"],
        135
    );
    let mut take = c.call("crossing_record", json!({"tick":130,"crossing":plan}))["take"].clone();
    let page = c.call(
        "crossing_survey_take",
        json!({"tick":130,"crossing_take":take}),
    );
    assert_eq!(
        page,
        invoke(
            &["crossing", "survey", "take", "130"],
            take.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(page["survey"]["source"], "take");
    assert_eq!(page["survey"]["available"], 130);
    assert_eq!(page["survey"]["turns_left"], 56);
    assert!(page["survey"]["seats"][0]["first_exposure"].is_null());
    let previous = c.call(
        "crossing_survey_take",
        json!({"tick":66,"crossing_take":take}),
    );
    let at_66 = |track: &Value| {
        track
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|at| at["boundary"].as_u64().unwrap() <= 66)
            .unwrap()["feet"]
            .clone()
    };
    assert_eq!(at_66(&page["survey"]["fox"]), previous["state"]["creature"]);
    for seat in 0..4 {
        assert_eq!(
            at_66(&page["survey"]["seats"][seat]["track"]),
            previous["state"]["players"][seat]
        );
    }
    assert_eq!(
        c.call(
            "crossing_survey_take",
            json!({"tick":131,"crossing_take":take})
        )["error"]["code"],
        "invalid_tick"
    );
    assert_eq!(
        c.call("crossing_survey", json!({"tick":187,"crossing":plan}))["error"]["code"],
        "invalid_tick"
    );
    assert_eq!(
        c.call("crossing_survey", json!({"tick":10,"file":"out.svg"}))["error"]["code"],
        "unknown_argument"
    );
    take["inputs"][8][0] = json!("wait");
    assert_eq!(
        c.call(
            "crossing_survey_take",
            json!({"tick":0,"crossing_take":take})
        )["error"]["code"],
        "invalid_crossing_take"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn survey_pages_preserve_every_move_in_a_long_recording() {
    let root = Root::new("survey-pages");
    let mut c = root.client(&[]);
    let mut plan = c.call("crossing_sample", json!({}))["crossing"].clone();
    plan["ticks"] = json!(512);
    plan["orders"] = json!(
        (0..512)
            .map(|tick| json!({
                "tick":tick, "seat":1,"action":if tick%2==0 {"west"} else {"east"}
            }))
            .collect::<Vec<_>>()
    );
    let page = c.call("crossing_survey", json!({"crossing":plan,"tick":512}));
    let (_, data) = reassemble(&mut c, page);
    let result: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        result,
        invoke(
            &["crossing", "survey", "512"],
            plan.to_string().as_bytes(),
            0
        )
    );
    let track = result["survey"]["seats"][0]["track"].as_array().unwrap();
    assert_eq!(track.len(), 513);
    assert_eq!(track[0]["feet"], track[512]["feet"]);
    assert_ne!(track[0]["feet"], track[1]["feet"]);
}

#[test]
fn crossing_tools_are_file_free_and_agree_with_cli() {
    let root = Root::new("crossing");
    let mut c = root.client(&[]);
    for op in ["sample", "schema"] {
        assert_eq!(
            c.call(&format!("crossing_{op}"), json!({})),
            invoke(&["crossing", op], &[], 0)
        );
    }
    let m = c.call("crossing_sample", json!({}))["crossing"].clone();
    let full = c.call("crossing_run", json!({}));
    assert_eq!(
        full,
        invoke(
            &["--read-only", "crossing", "run"],
            m.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(full["success"], true);
    let intent = c.call("crossing_inspect", json!({"tick":7,"crossing":m}));
    assert_eq!(
        intent,
        invoke(&["crossing", "inspect", "7", "--sample"], &[], 0)
    );
    assert_eq!(
        intent["turn"]["frame"]["commands"][0]["outcome"]["result"],
        "committed"
    );
    assert_eq!(
        intent["turn"]["frame"]["commands"][1]["outcome"]["result"],
        "claimed"
    );
    let saved = c.call("crossing_checkpoint", json!({"tick":35}));
    assert_eq!(
        saved,
        invoke(&["crossing", "checkpoint", "35", "--sample"], &[], 0)
    );
    let mut save = saved["save"].clone();
    assert_eq!(save["checkpoint"]["state"]["pending"]["slices"], 2);
    assert_eq!(
        c.call("crossing_resume", json!({"crossing_save":save})),
        full
    );
    assert_eq!(
        invoke(&["crossing", "resume"], save.to_string().as_bytes(), 0),
        full
    );
    save["checkpoint"]["state"]["supplies"]["timber"] = json!(500);
    assert_eq!(
        c.call("crossing_resume", json!({"crossing_save":save}))["error"]["code"],
        "invalid_crossing_save"
    );
    let mut other = m.clone();
    other["cost"] = json!(6);
    let incomplete = c.call("crossing_run", json!({"crossing":other}));
    assert_eq!(
        incomplete,
        invoke(&["crossing", "run"], other.to_string().as_bytes(), 5)
    );
    assert_eq!(incomplete["success"], false);
    let pair = json!({"expected":m,"observed":other});
    let diff = c.call("crossing_compare", json!({"crossings":pair}));
    assert_eq!(
        diff,
        invoke(&["crossing", "compare"], pair.to_string().as_bytes(), 3)
    );
    assert_eq!(diff["first_difference"]["tick"], 33);
    assert_eq!(
        c.call("crossing_inspect", json!({"tick":180}))["error"]["code"],
        "invalid_tick"
    );
    assert_eq!(
        c.call("crossing_inspect", json!({"tick":"--sample"}))["error"]["code"],
        "invalid_argument"
    );
    assert_eq!(
        c.call("crossing_run", json!({"file":"plan.json"}))["error"]["code"],
        "unknown_argument"
    );
    assert_eq!(
        c.call("crossing_run", json!({"crossing":null}))["error"]["code"],
        "invalid_crossing"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn hearth_sample_edit_record_and_retake_work_without_files() {
    let mut c = Client::ready(&[], None);
    let sample = c.call("crossing_sample", json!({"variant":"hearth"}));
    assert_eq!(sample, invoke(&["crossing", "sample", "hearth"], &[], 0));
    let mut plan = sample["crossing"].clone();
    let full = c.call("crossing_run", json!({"crossing":plan}));
    assert_eq!(full["success"], true);
    assert_eq!(full["state"]["fire"]["warmth"], json!([2, 2, 2, 2]));
    let saved = c.call("crossing_checkpoint", json!({"crossing":plan,"tick":35}));
    assert_eq!(
        c.call("crossing_resume", json!({"crossing_save":saved["save"]})),
        full
    );
    let clip = c.call("crossing_record", json!({"crossing":plan,"tick":34}));
    let extended = c.call(
        "crossing_extend",
        json!({"crossing_extension":{"take":clip["take"],"steps":[[null,null,"tend","tend"]]}}),
    );
    let take = &extended["take"];
    assert_eq!(take["checkpoint"]["state"]["supplies"]["timber"], 1);
    assert_eq!(take["checkpoint"]["state"]["fire"]["tended_by"], 3);
    plan["survival"]["fuel_ticks"] = json!(1);
    let changed = c.call(
        "crossing_retake",
        json!({"crossing_edit":{"take":take,"crossing":plan}}),
    );
    assert_eq!(changed["comparison"]["first_difference"]["tick"], 34);
    assert_eq!(changed["take"]["inputs"], take["inputs"]);
    assert_eq!(
        changed["take"]["checkpoint"]["state"]["fire"]["burn_until"],
        35
    );
}

#[test]
fn the_last_safe_tend_is_on_the_cold_pulse() {
    let mut c = Client::ready(&[], None);
    let sample = c.call("crossing_sample", json!({"variant":"hearth"}));
    let record = c.call(
        "crossing_record",
        json!({"crossing":sample["crossing"],"tick":98}),
    );
    for tick in [130, 131] {
        let mut steps = vec![json!([null, null, null, null]); 82];
        steps[0][3] = json!("wait");
        steps[tick - 98][3] = json!("tend");
        let end = c.call(
            "crossing_extend",
            json!({"crossing_extension":{"take":record["take"],"steps":steps}}),
        );
        let report = &end["replay"];
        assert_eq!(report["success"], tick == 130);
        assert_eq!(report["state"]["supplies"]["timber"], 0);
        let exposed = &report["state"]["fire"]["exposed_at"];
        if tick == 130 {
            assert_eq!(exposed, &json!([null, null, null, null]));
        } else {
            assert_eq!(exposed, &json!([130, 130, 130, 130]));
        }
    }
}
#[test]
fn maximum_turn_and_order_counts_round_trip_through_mcp_pages() {
    use taktvale_action::crossing::{MAX_ORDERS, MAX_TICKS};
    let mut c = Client::ready(&[], None);
    let mut plan = c.call("crossing_sample", json!({}))["crossing"].take();
    plan["ticks"] = json!(MAX_TICKS);
    let count = MAX_TICKS as usize * 4 / MAX_ORDERS;
    plan["orders"] = Value::Array(
        (0..MAX_ORDERS)
            .map(|i| {
                json!({"seat":1+i%4,"tick":i/4*count,
        "action":"north","count":count})
            })
            .collect(),
    );
    let pages = c.call("crossing_record", json!({"crossing":plan,"tick":MAX_TICKS}));
    let (_, data) = reassemble(&mut c, pages);
    assert!(data.len() > 128 * 1024);
    let mut parsed: Value = serde_json::from_str(&data).unwrap();
    let take = parsed["take"].take();
    assert_eq!(take["inputs"].as_array().unwrap().len(), MAX_TICKS as usize);
    let result = c.call(
        "crossing_playback",
        json!({"crossing_take":take,"tick":MAX_TICKS}),
    );
    assert_eq!(result["replay"], parsed["replay"]);
    let pages = c.call(
        "crossing_retake",
        json!({"crossing_edit":{"take":take,"crossing":plan}}),
    );
    let (_, data) = reassemble(&mut c, pages);
    let again: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(again["take"], take);
    assert_eq!(again["comparison"]["same_replay"], true);
}

#[test]
fn seat_overrides_and_retake_match_the_file_free_cli() {
    let root = Root::new("seat-take");
    let mut c = root.client(&[]);
    let start = c.call("crossing_record", json!({"tick":7}));
    assert_eq!(
        start,
        invoke(&["crossing", "record", "7", "--sample"], &[], 0)
    );
    let edit =
        json!({"take":start["take"],"steps":[["wait",null,null,null],[null,null,null,null]]});
    let next = c.call("crossing_extend", json!({"crossing_extension":edit}));
    assert_eq!(
        next,
        invoke(
            &["--read-only", "crossing", "extend"],
            edit.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(next["replay"]["state"]["supplies"]["felled_by"], 2);
    let take = &next["take"];
    assert_eq!(take["inputs"][7], json!(["wait", "fell", "wait", "wait"]));
    for tick in [0, 7, 9] {
        let frame = c.call(
            "crossing_playback",
            json!({"crossing_take":take,"tick":tick}),
        );
        assert_eq!(
            frame,
            invoke(
                &["crossing", "playback", &tick.to_string()],
                take.to_string().as_bytes(),
                0
            )
        );
        assert_eq!(frame["view"]["state"]["tick"], tick);
        assert_eq!(frame["next"].is_null(), tick == 9);
    }
    assert_eq!(
        c.call("crossing_playback", json!({"crossing_take":take,"tick":10}))["error"]["code"],
        "invalid_tick"
    );
    let recorded = c.call(
        "crossing_record",
        json!({"tick":180,"crossing":take["crossing"]}),
    );
    let mut edited = take["crossing"].clone();
    edited["cost"] = json!(6);
    edited["orders"] = json!([]);
    let pair = json!({"take":recorded["take"],"crossing":edited});
    let changed = c.call("crossing_retake", json!({"crossing_edit":pair}));
    assert_eq!(
        changed,
        invoke(&["crossing", "retake"], pair.to_string().as_bytes(), 0)
    );
    assert_eq!(changed["comparison"]["first_difference"]["tick"], 33);
    assert_eq!(changed["replay"]["success"], false);
    assert_eq!(changed["take"]["inputs"], recorded["take"]["inputs"]);
    assert_eq!(
        changed["replay"]["input_sha256"],
        recorded["replay"]["input_sha256"]
    );
    let mut invalid = take.clone();
    invalid["inputs"][7][0] = json!("fell");
    assert_eq!(
        c.call(
            "crossing_playback",
            json!({"crossing_take":invalid,"tick":0})
        )["error"]["code"],
        "invalid_crossing_take"
    );
    assert_eq!(
        c.call(
            "crossing_extend",
            json!({"crossing_extension":{"take":take,"steps":[]}})
        )["error"]["code"],
        "invalid_crossing_extension"
    );
    assert_eq!(
        c.call(
            "crossing_retake",
            json!({"crossing_edit":{"take":invalid,"crossing":edited}})
        )["error"]["code"],
        "invalid_crossing_edit"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn saved_contact_reports_and_refusals_match_the_cli() {
    let mut c = Client::ready(&[], None);
    let checkpoint = invoke(&["frontier", "checkpoint", "1030", "--sample"], &[], 0);
    let mut save = checkpoint["save"].clone();
    let bytes = save.to_string();
    let args = json!({"expedition":save, "boundary":1020});
    let report = c.call("frontier_explain", args.clone());
    assert_eq!(
        report,
        invoke(&["frontier", "explain", "1020"], bytes.as_bytes(), 0)
    );
    assert_eq!(report["end_trace"], save["trace"]);
    assert_eq!(report["input"], 1019);
    let mut timed = c.call("frontier_profile", args);
    assert_eq!(
        timed
            .as_object_mut()
            .unwrap()
            .remove("timing")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        17
    );
    assert_eq!(timed, report);
    for (boundary, expected) in [
        (0, "invalid_boundary"),
        (901, "not_a_combat_input"),
        (1031, "invalid_boundary"),
    ] {
        let denied = c.call(
            "frontier_explain",
            json!({"expedition":save,"boundary":boundary}),
        );
        assert_eq!(denied["error"]["code"], expected);
        assert_eq!(
            denied,
            invoke(
                &["frontier", "explain", &boundary.to_string()],
                bytes.as_bytes(),
                2
            )
        );
    }
    save["state"] = json!("0".repeat(64));
    assert_eq!(
        c.call(
            "frontier_profile",
            json!({"expedition":save, "boundary":1020})
        )["error"]["code"],
        "replay_diverged"
    );
}

#[test]
fn world_checkpoints_match_the_read_only_cli_across_combat_and_return() {
    let mut c = Client::ready(&[], None);
    let mut call = |name: &str, args: Value| {
        let data = c.call(name, args);
        if data["page"].is_object() {
            serde_json::from_str(&reassemble(&mut c, data).1).unwrap()
        } else {
            data
        }
    };
    let cli = |args: &[&str], input: &[u8], code| {
        let mut command = vec!["--read-only", "frontier", "world"];
        command.extend_from_slice(args);
        invoke(&command, input, code)
    };
    let schema = call("frontier_world_schema", json!({}));
    assert_eq!(schema, cli(&["schema"], &[], 0));
    assert_eq!(
        schema["world_save_schema"]["properties"]["first_tick"]["type"],
        "string"
    );
    let start = call("frontier_world_checkpoint", json!({}));
    assert_eq!(start, cli(&["checkpoint", "--sample"], &[], 0));
    assert_eq!(start["world_save"]["spans"], json!([]));
    let old = invoke(&["frontier", "checkpoint", "901", "--sample"], &[], 0);
    let placement = json!({
        "anchor":start["world_save"]["anchor"],
        "first_tick":start["world_save"]["first_tick"],
        "expedition":old["save"]
    });
    let placed = call("frontier_world_checkpoint", json!({"placement":placement}));
    assert_eq!(
        placed,
        cli(&["checkpoint"], placement.to_string().as_bytes(), 0)
    );
    let save = &placed["world_save"];
    assert_eq!(save["expedition"], old["save"]);
    assert_eq!(save["world_tick"], "9007199254741891");
    let handoff = call("frontier_world_handoff", json!({"world_save":save}));
    assert_eq!(handoff, cli(&["handoff"], save.to_string().as_bytes(), 0));
    assert_eq!(handoff["before"]["region"]["clock"], "wildlife");
    assert_eq!(handoff["after"]["region"]["clock"], "encounter");
    assert_eq!(handoff["transfer"]["tip"], save["digest"]);
    let earlier = call(
        "frontier_world_handoff",
        json!({"world_save":save, "boundary":900}),
    );
    assert_eq!(
        earlier,
        cli(&["handoff", "900"], save.to_string().as_bytes(), 0)
    );
    assert_eq!(earlier["after"], handoff["before"]);
    let bad = call(
        "frontier_world_handoff",
        json!({"world_save":save, "boundary":902}),
    );
    assert_eq!(bad["error"]["code"], "invalid_boundary");
    let mid = call(
        "frontier_world_resume",
        json!({"world_save":save,"boundary":1801}),
    );
    assert_eq!(
        mid,
        cli(&["resume", "1801"], save.to_string().as_bytes(), 0)
    );
    assert_eq!(mid["restored"], 901);
    assert_eq!(mid["clocks"], json!({"wildlife":901,"encounter":900}));
    assert_eq!(mid["valley_positions"], placed["valley_positions"]);
    let resume = &mid["world_save"];
    let end = call("frontier_world_resume", json!({"world_save":resume}));
    assert_eq!(end, cli(&["resume"], resume.to_string().as_bytes(), 0));
    assert_eq!(end["stage"], "won");
    assert_eq!(end["clocks"], json!({"wildlife":1167,"encounter":2351}));
    assert_eq!(end["world_save"]["world_tick"], "9007199254744508");
    assert_eq!(end["world_save"]["expedition"]["mission"]["rules"], 2);
    assert_eq!(end["world_save"]["spans"][2]["first_local"], 901);
    assert_eq!(
        end["world_save"]["spans"][2]["first_world"],
        "9007199254744242"
    );
    let direct = cli(&["resume"], start["world_save"].to_string().as_bytes(), 0);
    assert_eq!(end["world_save"], direct["world_save"]);
    let held = cli(&["resume", "901"], save.to_string().as_bytes(), 0);
    assert_eq!(held["world_save"], *save);
    let backwards = call(
        "frontier_world_resume",
        json!({"world_save":save,"boundary":900}),
    );
    assert_eq!(
        backwards,
        cli(&["resume", "900"], save.to_string().as_bytes(), 2)
    );
    assert_eq!(backwards["error"]["code"], "invalid_boundary");
    let mut corrupt = save.clone();
    corrupt["anchor"]["region"][1] = json!(111);
    let denied = call("frontier_world_resume", json!({"world_save":corrupt}));
    assert_eq!(denied, cli(&["resume"], corrupt.to_string().as_bytes(), 2));
    assert_eq!(denied["error"]["code"], "world_save_digest");
    assert!(denied.get("world_save").is_none());
}

#[test]
fn survival_runs_inspections_and_first_differences_match_the_cli() {
    let mut c = Client::ready(&[], None);
    for op in ["schema", "sample"] {
        assert_eq!(
            c.call(&format!("frontier_{op}"), json!({})),
            invoke(&["frontier", op], &[], 0)
        );
    }
    let mut m = c.call("frontier_sample", json!({}))["mission"].clone();
    m["ticks"] = json!(100);
    assert_eq!(
        c.call("frontier_run", json!({"mission":m})),
        invoke(&["frontier", "run"], m.to_string().as_bytes(), 5)
    );
    assert_eq!(
        c.call("frontier_inspect", json!({"mission":m,"tick":5})),
        invoke(&["frontier", "inspect", "5"], m.to_string().as_bytes(), 0)
    );
    let checkpoint = c.call("frontier_checkpoint", json!({"mission":m,"tick":88}));
    assert_eq!(
        checkpoint,
        invoke(
            &["frontier", "checkpoint", "88"],
            m.to_string().as_bytes(),
            0
        )
    );
    let save = &checkpoint["save"];
    assert_eq!(
        c.call("frontier_resume", json!({"expedition":save})),
        invoke(&["frontier", "resume"], save.to_string().as_bytes(), 5)
    );
    let mut p = json!({"expected":m,"observed":m});
    p["observed"]["controls"] =
        json!([{"tick":4,"ticks":1,"slot":0,"input":{"x":0,"z":0,"button":"use"}}]);
    let diff = c.call("frontier_compare", json!({"missions":p}));
    assert_eq!(
        diff,
        invoke(&["frontier", "compare"], p.to_string().as_bytes(), 3)
    );
    assert_eq!(diff["first"]["input"]["tick"], 4);
    assert_eq!(diff["first"]["party"]["tick"], 5);
    assert_eq!(diff["first"]["events"]["tick"], 4);
    m["land"]["path"] = json!("untrusted");
    assert_eq!(
        c.call("frontier_run", json!({"mission":m}))["error"]["code"],
        "invalid_mission"
    );
    assert_eq!(
        c.call("frontier_inspect", json!({"file":"other","tick":5}))["error"]["code"],
        "unknown_argument"
    );
}

#[test]
fn carry_to_the_depot_using_only_inline_mcp_data() {
    let root = Root::new("cedar-camp");
    let mut c = root.client(&[]);
    let plan = c.call("crossing_sample", json!({"variant":"cedar"}));
    assert_eq!(plan, invoke(&["crossing", "sample", "cedar"], &[], 0));
    let guide = &plan["crossing"];
    let audit = c.call("crossing_audit", json!({"crossing":guide}));
    assert_eq!(audit["success"], true);
    let survey = c.call("crossing_survey", json!({"crossing":guide,"tick":41}));
    assert_eq!(survey["survey"]["seats"][2]["pickup_in_range"], true);
    let start = c.call("crossing_record", json!({"crossing":guide,"tick":41}));
    let input = json!({"take":start["take"],"steps":[["haul",null,"haul",null]]});
    let next = c.call("crossing_extend", json!({"crossing_extension":input}));
    assert_eq!(
        next,
        invoke(&["crossing", "extend"], input.to_string().as_bytes(), 0)
    );
    assert_eq!(
        next["take"]["checkpoint"]["state"]["hauling"]["carried"],
        json!([4, 0, 4, 0])
    );
    let pending = c.call(
        "crossing_survey_take",
        json!({"tick":42,"crossing_take":next["take"]}),
    );
    assert_eq!(pending["state"]["hauling"]["at_log"], 0);
    assert_eq!(pending["survey"]["seats"][0]["deposit_in_range"], false);
    let at = c.call("crossing_checkpoint", json!({"crossing":guide,"tick":58}));
    assert_eq!(
        c.call("crossing_resume", json!({"crossing_save":at["save"]}))["trace_sha256"],
        audit["trace_sha256"]
    );
}

#[test]
fn compile_team_tasks_read_only_and_replay_the_returned_plan() {
    let root = Root::new("compose-brief");
    let mut c = root.client(&[]);
    let mut sample = c.call("crossing_brief", json!({}));
    assert_eq!(sample, invoke(&["crossing", "brief"], &[], 0));
    let brief = &mut sample["crossing_brief"];
    let compose =
        |c: &mut Client, value: &Value| c.call("crossing_compose", json!({"crossing_brief":value}));
    let r = compose(&mut c, brief);
    assert_eq!(
        r,
        invoke(
            &["--read-only", "crossing", "compose"],
            brief.to_string().as_bytes(),
            0
        )
    );
    assert_eq!(
        r["trace_sha256"],
        "822b1c4cc60bb86c3ba9f04772af16b25d8c858a8cda48da54891cd37aa159f9"
    );
    assert_eq!(r["composition"]["stages"][2]["end"], 67);
    let ran = c.call("crossing_run", json!({"crossing":r["crossing"]}));
    assert_eq!(ran["trace_sha256"], r["trace_sha256"]);
    brief["stages"][1]["tasks"][0]["job"] = json!("deposit");
    let refused = compose(&mut c, brief);
    assert_eq!(
        refused,
        invoke(&["crossing", "compose"], brief.to_string().as_bytes(), 5)
    );
    assert_eq!(refused["composition"]["problem"]["code"], "empty_hands");
    brief["stages"][0]["tasks"][0]["seat"] = json!(9);
    assert_eq!(
        compose(&mut c, brief)["error"]["code"],
        "invalid_crossing_brief"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn expedition_cues_compile_through_read_only_tools_and_check_the_actual_attack() {
    let root = Root::new("expedition-cues");
    let mut c = root.client(&[]);
    let mut example = c.call("frontier_brief", json!({}));
    assert_eq!(example, invoke(&["frontier", "brief"], &[], 0));
    let brief = &mut example["expedition_brief"];
    let compile = |c: &mut Client, b: &Value, code: i32| {
        let cli = invoke(
            &["--read-only", "frontier", "compose"],
            b.to_string().as_bytes(),
            code,
        );
        let mut mcp = c.call("frontier_compose", json!({"expedition_brief":b}));
        if mcp["page"].is_object() {
            mcp = serde_json::from_str(&reassemble(c, mcp).1).unwrap();
        }
        assert_eq!(cli, mcp);
        cli
    };
    let result = compile(&mut c, brief, 0);
    assert_eq!(result["won"], true);
    assert_eq!(result["resolved"][0]["first_hit"]["tick"], 964);
    let saved = &result["save"];
    let resumed = c.call("frontier_resume", json!({"expedition":saved}));
    assert_eq!(resumed["trace"], saved["trace"]);
    assert_eq!(resumed["state"], saved["state"]);
    assert_eq!(resumed["rewards"], json!([1, 1, 1, 1]));
    let inspect = c.call(
        "frontier_inspect",
        json!({"mission":saved["mission"],"tick":964}),
    );
    assert_eq!(inspect["events"]["combat"]["strikes"][0]["damage"], 42);

    brief["mission"]["ticks"] = json!(950);
    let early = compile(&mut c, brief, 2);
    assert_eq!(early["error"]["code"], "cue_budget");
    assert!(early.get("save").is_none());
    brief["mission"]["ticks"] = json!(800);
    let missed = compile(&mut c, brief, 5);
    assert_eq!(missed["error"]["code"], "cue_unreached");
    assert_eq!(missed["error"]["boundary"], 800);
    brief["sheet"]["cues"] = json!([]);
    let partial = compile(&mut c, brief, 5);
    assert_eq!(partial["compiled"], true);
    assert_eq!(partial["won"], false);
    assert_eq!(partial["save"]["tick"], 800);
    brief["sheet"]["unexpected"] = json!(42);
    assert_eq!(
        compile(&mut c, brief, 2)["error"]["code"],
        "invalid_expedition_brief"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn a_verified_escape_is_identical_over_the_cli_and_mcp() {
    let mut c = Client::ready(&[], None);
    let mut sample = invoke(&["frontier", "sample"], &[], 0)["mission"].clone();
    sample["rules"] = json!(1);
    let save = invoke(
        &["--read-only", "frontier", "checkpoint", "1045"],
        sample.to_string().as_bytes(),
        0,
    )["save"]
        .clone();
    let argument =
        |boundary: u32, slot: u8| json!({"expedition":save,"slot":slot,"boundary":boundary});
    let pages = c.call("frontier_evade", argument(1020, 3));
    let (_, data) = reassemble(&mut c, pages);
    let report: Value = serde_json::from_str(&data).unwrap();
    let recorded = save.to_string();
    assert_eq!(
        report,
        invoke(
            &["--read-only", "frontier", "evade", "1020", "3"],
            recorded.as_bytes(),
            0
        )
    );
    assert_eq!(report["original"]["hp_removed"], 24);
    let selected = report["selected"].as_u64().unwrap() as usize;
    assert_eq!(report["trials"][selected]["outcome"], "evaded");
    assert_eq!(report["save"]["tick"], 1045);
    let branch = c.call(
        "frontier_explain",
        json!({"expedition":report["save"],"boundary":1020}),
    );
    assert!(
        branch["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["check"]["candidate"]["target"] == 3 && r["check"]["result"] == "dodged")
    );
    for (boundary, slot, code) in [
        (0, 3, "invalid_boundary"),
        (1020, 4, "invalid_slot"),
        (901, 3, "not_a_combat_input"),
        (1021, 3, "not_a_received_hit"),
    ] {
        let a = c.call("frontier_evade", argument(boundary, slot));
        assert_eq!(a["error"]["code"], code);
        assert_eq!(
            a,
            invoke(
                &[
                    "frontier",
                    "evade",
                    &boundary.to_string(),
                    &slot.to_string()
                ],
                recorded.as_bytes(),
                2
            )
        );
    }
    let mut invalid = argument(1020, 3);
    invalid["expedition"]["trace"] = json!("0".repeat(64));
    assert_eq!(
        c.call("frontier_evade", invalid)["error"]["code"],
        "replay_diverged"
    );
}

#[test]
fn campaign_outline_can_explain_a_failed_hike_and_publish_a_fixed_project() {
    let root = Root::new("outline");
    let mut c = root.client(&[]);
    let mut call = |name: &str, args: Value| {
        let result = c.call(name, args);
        if result["page"].is_object() {
            serde_json::from_str(&reassemble(&mut c, result).1).unwrap()
        } else {
            result
        }
    };
    let cli = |args: &[&str], data: &[u8], code| {
        let mut flags = vec!["--read-only", "frontier", "campaign"];
        flags.extend_from_slice(args);
        invoke(&flags, data, code)
    };
    let guide = call("frontier_campaign_outline", json!({}));
    assert_eq!(guide, cli(&["outline"], &[], 0));
    let mut hunt = guide["hunt_outline"].clone();
    let fight = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":hunt}),
    );
    assert_eq!(fight, cli(&["compose"], hunt.to_string().as_bytes(), 0));
    assert_eq!(fight["trials"][1]["attacks"][2]["id"], "backhand");
    assert_eq!(
        fight["trials"][1]["attacks"][2]["hits_by_seat"],
        json!([1, 0, 1, 2])
    );
    hunt["encounters"][0]["moves"][1]["active"] = json!(1);
    let range = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":hunt}),
    );
    assert_eq!(range["error"]["field"], "/encounters/0/moves/1/active");
    let mut valley = guide["valley_outline"].clone();
    let layout = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":valley,"detail":"project"}),
    );
    assert_eq!(
        layout,
        cli(&["compose", "project"], valley.to_string().as_bytes(), 0)
    );
    assert_eq!(layout["completed_paths"], 2);
    assert_eq!(
        layout["campaign_project"]["missions"][1]["mission"]["routes"][0],
        json!([
            "fir",
            "bell-foundry",
            "pontoon",
            "lookout",
            "upper-court",
            "reed-light"
        ])
    );
    valley["valleys"][1]["props"][7]["at"] = json!([26, 7]);
    let collision = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":valley}),
    );
    assert_eq!(collision["error"]["code"], "site_overlap");
    assert_eq!(collision["error"]["field"], "/valleys/1/props/7/at");
    let outline = &guide["campaign_outline"];
    assert_eq!(outline["catalog"], guide["catalog"]);
    let mut broken = outline.clone();
    broken["chapters"][4]
        .as_object_mut()
        .unwrap()
        .remove("pack");
    let failure = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":broken,"detail":"project"}),
    );
    assert_eq!(
        failure,
        cli(&["compose", "project"], broken.to_string().as_bytes(), 3)
    );
    assert!(failure.get("campaign_project").is_none());
    assert_eq!(failure["completed_paths"], 2);
    let issue = &failure["paths"][2]["issue"];
    assert_eq!(issue["outline_pointer"], "/chapters/4");
    assert_eq!(issue["remaining"]["missing"]["timber"], 2);
    assert_eq!(issue["stage"], "frozen");
    let mut full = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":outline,"detail":"project"}),
    );
    let project = full
        .as_object_mut()
        .unwrap()
        .remove("campaign_project")
        .unwrap();
    assert_eq!(full, cli(&["compose"], outline.to_string().as_bytes(), 0));
    assert_eq!(full["completed_paths"], 3);
    let check = call(
        "frontier_campaign_check",
        json!({"campaign_project":project}),
    );
    assert_eq!(full["campaign"], check["campaign"]);
    assert_eq!(full["paths"], check["paths"]);
    let mut stale = outline.clone();
    stale["catalog"] = json!("0".repeat(64));
    let err = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":stale}),
    );
    assert_eq!(err["error"]["code"], "catalog_mismatch");
    assert_eq!(err["error"]["field"], "/catalog");
    let err = call(
        "frontier_campaign_compose",
        json!({"campaign_outline":outline,"detail":"file"}),
    );
    assert_eq!(err["error"]["code"], "usage");
}

#[test]
fn campaign_sources_and_branch_replays_use_only_the_request() {
    let root = Root::new("campaign");
    let mut c = root.client(&[]);
    let mut call = |name: &str, args: Value| {
        let result = c.call(name, args);
        if result["page"].is_object() {
            serde_json::from_str(&reassemble(&mut c, result).1).unwrap()
        } else {
            result
        }
    };
    let cli = |args: &[&str], data: &[u8], code| {
        let mut flags = vec!["--read-only", "frontier", "campaign"];
        flags.extend_from_slice(args);
        invoke(&flags, data, code)
    };
    let schema = call("frontier_campaign_schema", json!({}));
    assert_eq!(schema, cli(&["schema"], &[], 0));
    let fields = &schema["campaign_project_schema"]["properties"];
    assert_eq!(
        fields["campaign"]["properties"]["first_tick"]["type"],
        "string"
    );
    let mission = &fields["missions"]["items"]["properties"]["mission"]["properties"];
    assert_eq!(mission["format"]["const"], 1);
    assert!(mission.get("deployment").is_none());
    let example = call("frontier_campaign_sample", json!({}));
    assert_eq!(example, cli(&["sample"], &[], 0));
    let p = &example["campaign_project"];
    let check = call("frontier_campaign_check", json!({"campaign_project":p}));
    assert_eq!(check, cli(&["check"], p.to_string().as_bytes(), 0));
    assert_eq!(check["campaign"], example["campaign"]);
    assert_eq!(check["completed_paths"], 2);
    let route = "spark,ford,crown";
    let run = call(
        "frontier_campaign_check",
        json!({"campaign_project":p,"route":route}),
    );
    assert_eq!(run, cli(&["check", route], p.to_string().as_bytes(), 0));
    assert_eq!(run["complete"], true);
    assert_eq!(run["world_tick"], "9007199254749583");
    assert_eq!(run["rewards"], json!([3, 3, 3, 3]));
    let resumed = call(
        "frontier_world_resume",
        json!({"world_save":run["world_save"]}),
    );
    assert_eq!(resumed["world_save"], run["world_save"]);
    let mut invalid = p.clone();
    invalid["missions"].as_array_mut().unwrap().reverse();
    invalid["missions"][1]["mission"]["ticks"] = json!(0);
    let issue = call(
        "frontier_campaign_check",
        json!({"campaign_project":invalid}),
    );
    assert_eq!(issue["error"]["code"], "mission_limit");
    assert_eq!(issue["error"]["field"], "/missions/1/mission");
    invalid["missions"][1]["chapter"] = json!("crown");
    let duplicate = call(
        "frontier_campaign_check",
        json!({"campaign_project":invalid}),
    );
    assert_eq!(duplicate["error"]["field"], "/missions/1/chapter");
    let mut revised = p.clone();
    revised["campaign"]["chapters"][2]["pack"]["stone"] = json!(3);
    let blocked = call(
        "frontier_campaign_check",
        json!({"campaign_project":revised}),
    );
    assert_eq!(blocked, cli(&["check"], revised.to_string().as_bytes(), 3));
    assert_eq!(blocked["completed_paths"], 1);
    assert_eq!(blocked["paths"][1]["issue"]["missing"]["stone"], 1);
    assert_ne!(blocked["campaign"], check["campaign"]);
    for (args, code) in [
        (
            json!({"route":"spark,ford","campaign_project":p,"path":"campaign.json"}),
            "unknown_argument",
        ),
        (
            json!({"campaign_project":p,"route":"spark,crown"}),
            "chapter_locked",
        ),
        (
            json!({"campaign_project":p,"route":"spark,"}),
            "expected_route",
        ),
        (
            json!({"campaign_project":p,"route":false}),
            "invalid_argument",
        ),
        (
            json!({"campaign_project":revised,"route":"spark,quarry"}),
            "depot_shortage",
        ),
        (
            json!({"campaign_project":p["campaign"]}),
            "invalid_campaign_project",
        ),
    ] {
        assert_eq!(call("frontier_campaign_check", args)["error"]["code"], code);
    }
    assert_eq!(std::fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn settlement_steps_are_read_only_and_return_replayable_pages() {
    let mut c = Client::ready(&[], None);
    let example = c.call("camp_brief", json!({}));
    assert_eq!(example, invoke(&["camp", "brief"], &[], 0));
    assert_eq!(
        example["brief_schema"]["required"],
        json!(["steps", "version"])
    );
    assert_eq!(
        example["extension_schema"]["required"],
        json!(["steps", "supply", "version"])
    );
    assert_eq!(
        example["extension_schema"]["properties"]["steps"],
        example["brief_schema"]["properties"]["steps"]
    );
    assert!(
        example["extension_schema"]["properties"]
            .get("map")
            .is_none()
    );
    let extension = serde_json::to_vec(&example["camp_extension"]).unwrap();
    taktvale_action::camp::brief::Extension::read(&extension).unwrap();
    let source = &example["camp_brief"];
    let product = c.call("camp_compose", json!({"camp_brief":source}));
    assert_eq!(
        product,
        invoke(&["camp", "compose"], source.to_string().as_bytes(), 0)
    );
    let run = c.call("camp_run", json!({"plan":product["plan"]}));
    assert_eq!(run["final"]["state"], product["state"]);
    let blocked = json!({"version":1,"steps":[{"order":{"player":1,"task":{"craft":"board"}}}]});
    let result = c.call("camp_compose", json!({"camp_brief":blocked}));
    assert_eq!(
        result,
        invoke(&["camp", "compose"], blocked.to_string().as_bytes(), 3)
    );
    assert_eq!(result["problem"]["cause"]["reason"], "missing");
    assert_eq!(
        result["problem"]["cause"]["missing"],
        json!([2, 0, 0, 0, 0])
    );
    assert!(result.get("plan").is_none());

    let mut steps = vec![];
    for _ in 0..4 {
        for x in [511, 0] {
            steps.push(json!({"walk":{"player":1,"to":[x,x]}}));
        }
    }
    let route = json!({"version":1,"steps":steps});
    let paged = c.call("camp_compose", json!({"camp_brief":route}));
    let (_, data) = reassemble(&mut c, paged);
    assert_eq!(
        serde_json::from_str::<Value>(&data).unwrap(),
        invoke(&["camp", "compose"], route.to_string().as_bytes(), 0)
    );
}
