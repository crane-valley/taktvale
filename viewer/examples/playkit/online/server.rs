//! A dedicated install must work without the client executables or the scene.
use super::*;
use std::io::Write;

const GUIDE: &str = include_str!("../ONLINE-SERVER.md");

pub(in super::super) fn install(dir: &Path) -> Result<Value> {
    fs::write(dir.join("START-HERE.md"), GUIDE)?;
    capabilities(dir)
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
        .arg(keys))?;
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
                && info["relayed"] == (route == "--relay"),
            "Unexpected race host"
        );
        let end = stop(&mut host)?;
        ensure!(
            end["drained"] == true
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
