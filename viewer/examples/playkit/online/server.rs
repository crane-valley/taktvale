//! A dedicated install must work without the client executables or the scene.
use super::*;
use std::io::Write;

const GUIDE: &str = include_str!("../ONLINE-SERVER.md");

pub(in super::super) fn install(dir: &Path) -> Result<Value> {
    fs::write(dir.join("START-HERE.md"), GUIDE)?;
    capabilities(dir)
}

pub(in super::super) fn check_packages(packages: &[Value]) -> Result<()> {
    for package in packages {
        let name = package["name"].as_str().context("Missing crate name")?;
        if package["source"].is_null() {
            ensure!(
                matches!(name, "taktvale-action" | "taktvale-compound"),
                "Unexpected room server crate {name}"
            );
        }
        ensure!(
            !matches!(name, "winit" | "wgpu" | "cpal" | "rodio" | "egui" | "png")
                && !name.starts_with("wgpu-"),
            "Client dependency in room server: {name}"
        );
    }
    for required in [
        "taktvale-action",
        "taktvale-compound",
        "rustls",
        "rcgen",
        "aws-lc-rs",
    ] {
        ensure!(
            packages.iter().any(|package| package["name"] == required),
            "Missing room dependency {required}"
        );
    }
    Ok(())
}

#[test]
fn check_the_room_before_combining_its_inventory_with_the_players() {
    let mut packages = vec![
        json!({"name":"taktvale-action"}),
        json!({"name":"taktvale-compound"}),
    ];
    for name in ["rustls", "rcgen", "aws-lc-rs"] {
        assert!(check_packages(&packages).is_err());
        packages.push(json!({"name":name,"source":"registry"}));
    }
    check_packages(&packages).unwrap();
    for unwanted in [
        json!({"name":"taktvale-d3d12"}),
        json!({"name":"winit","source":"registry"}),
        json!({"name":"wgpu-hal","source":"registry"}),
    ] {
        packages.push(unwanted);
        assert!(check_packages(&packages).is_err());
        packages.pop();
    }
}

fn check_files(dir: &Path) -> Result<()> {
    let bin = binary(ENTRY);
    for file in inventory(dir)?.keys() {
        ensure!(
            file == &bin
                || file.starts_with("licenses/")
                || matches!(
                    file.as_str(),
                    "LICENSE" | "NOTICE" | "THIRD_PARTY_NOTICES.md" | "kit.json" | "START-HERE.md"
                ),
            "Unexpected dedicated server payload {file}"
        );
    }
    Ok(())
}

fn stop(proc: &mut Peer) -> Result<Value> {
    proc.child
        .stdin
        .as_mut()
        .context("Missing console")?
        .write_all(b"stop\n")?;
    let stopped = proc.read("stopped")?;
    proc.finish()?;
    Ok(stopped)
}

fn check_server(dir: &Path, out: &Path, keys: &Path) -> Result<()> {
    run(payload::client(dir, ENTRY)
        .args(["provision", "race", "2"])
        .arg(keys)
        .arg("--observers"))?;
    let mut relay = Peer::launch(
        payload::client(dir, ENTRY)
            .arg("relay")
            .arg(keys.join("relay"))
            .args(["--listen", "127.0.0.1:0"]),
    )?;
    let ready = relay.read("relaying")?;
    let addr = ready["endpoint"]
        .as_str()
        .context("Missing relay endpoint")?;
    let mut result = None;
    for (op, route, target) in [
        ("host", "--relay", addr),
        ("resume", "--listen", "127.0.0.1:0"),
    ] {
        let mut host = Peer::launch(
            payload::client(dir, ENTRY)
                .arg(op)
                .arg(keys.join("host"))
                .arg(out.join("race"))
                .args([route, target]),
        )?;
        let info = host.read("hosting")?;
        ensure!(
            info["game"] == "race"
                && info["seats"] == 2
                && info["cursor"] == 0
                && info["observers"] == true
                && info["relayed"] == (route == "--relay"),
            "Unexpected race host"
        );
        let mut reader = Peer::launch(
            payload::client(dir, ENTRY)
                .arg("observe")
                .arg(keys.join("observer-2"))
                .arg(if route == "--relay" {
                    route
                } else {
                    "--direct"
                })
                .arg(info["endpoint"].as_str().context("Missing room endpoint")?)
                .args(["64", "2"]),
        )?;
        let initial = reader.read("observation")?;
        let idle = reader.read("observation")?;
        let summary = reader.read("observed")?;
        reader.finish()?;
        ensure!(
            initial["seat"] == 2
                && initial["view"]["actors"][0]["id"] == 2
                && initial["sample"]["payload_bytes"] == 64
                && idle["view"] == initial["view"]
                && idle["sample"]["payload_bytes"] == 0
                && summary["images"] == 1
                && summary["idle"] == 1
                && summary["relayed"] == info["relayed"],
            "Expected one private lobby image followed by an idle reply"
        );
        let end = stop(&mut host)?;
        ensure!(
            end["drained"] == true
                && end["transport_errors"] == 0
                && end["observation_delivery"]["drained"] == true
                && end["observation_delivery"]["transport_errors"] == 0
                && end["cursor"] == 0
                && end["state"].is_string()
                && end["tip"].is_string(),
            "Host did not stop cleanly"
        );
        if let Some(old) = result.replace(end.clone()) {
            ensure!(old == end, "Recovered race differs");
        }
    }
    ensure!(
        stop(&mut relay)?["role"] == "relay",
        "Unexpected relay shutdown"
    );
    Ok(())
}

pub(in super::super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    check_files(dir)?;
    let meta: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    ensure!(
        meta["online_server"] == capabilities(dir)?
            && fs::read(dir.join("START-HERE.md"))? == GUIDE.as_bytes(),
        "Inconsistent dedicated server kit"
    );
    with_private(out, |private| check_server(dir, out, &private.join("room")))
}
