#[path = "regions/watch.rs"]
mod watch;

use super::{MAX_WORLD_SAVE, Path, Result, Value, json, read};
use taktvale_action::frontier::world::{WorldSave, handoff};

fn world(file: &str) -> Result<WorldSave> {
    Ok(WorldSave::read(&read(Path::new(file), MAX_WORLD_SAVE)?)?)
}

fn split_tls(args: &[String]) -> (&[String], Option<&Path>) {
    match args {
        [rest @ .., flag, dir] if flag == "--tls" => (rest, Some(Path::new(dir))),
        _ => (args, None),
    }
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [op, dir, rest @ ..] = args else {
        return Err("Expected regions OP DIR ...".into());
    };
    let root = Path::new(dir);
    let mut out = match (op.as_str(), rest) {
        ("create", [seed]) => handoff::create(root, world(seed)?)?,
        ("bootstrap", [member, group, seed]) => {
            handoff::quorum::bootstrap(root, member, group, world(seed)?)?
        }
        ("provision", [cluster]) => {
            handoff::quorum::provision_tls(root, cluster)?;
            json!({"version":1,"cluster":cluster,"transport":"mtls-1.3",
                "voters":["a","b","c"],"clients":["client-1","client-2"],"valid_days":90})
        }
        ("provision", [cluster, flag]) if flag == "--players" => {
            handoff::quorum::provision_players(root, cluster)?;
            json!({"version":1,"cluster":cluster,"transport":"mtls-1.3","profile":"players",
                "voters":["a","b","c"],"steward":"steward",
                "players":["player-1","player-2","player-3","player-4"],"valid_days":90})
        }
        ("client", [a, b, c, options @ ..]) => {
            let (extra, identity) = split_tls(options);
            if !extra.is_empty() {
                return Err("Expected [--tls IDENTITY_DIR]".into());
            }
            let ports = [a.parse()?, b.parse()?, c.parse()?];
            let mut client = match identity {
                Some(path) => handoff::quorum::RegionClient::authenticated(dir, ports, path)?,
                None => handoff::quorum::RegionClient::new(dir, ports)?,
            };
            client.run(std::io::stdin().lock(), std::io::stdout().lock())?
        }
        ("watch", [member, group, a, b, c, port, cluster, options @ ..]) => watch::run(
            root, member, group, [a.parse()?, b.parse()?, c.parse()?],
            port.parse()?, cluster, options,
        )?,
        ("serve", [member, group, a, b, c, options @ ..]) => {
            let (mode, tls) = split_tls(options);
            let (auto_failover, client) = match mode {
                [] => (false, None),
                [flag] if flag == "--auto-failover" => (true, None),
                [auto, flag, port, cluster] if auto == "--auto-failover" && flag == "--client-port" =>
                    (true, Some((port.parse()?, cluster.as_str()))),
                _ => return Err("Expected [--auto-failover [--client-port PORT CLUSTER]] [--tls IDENTITY_DIR]".into()),
            };
            handoff::quorum::serve_with(
                root, member, group, [a.parse()?, b.parse()?, c.parse()?],
                handoff::quorum::ServeOptions { auto_failover, client, tls },
                std::io::stdin().lock(), std::io::stdout().lock(),
            )?
        }
        ("inspect", []) => handoff::inspect(root)?,
        ("advance", [writer, tip, until, source @ ..]) => {
            let tape = match source {
                [] => None,
                [key, file] if key == "--tape" => Some(world(file)?),
                _ => return Err("Expected --tape WORLD_FILE".into()),
            };
            handoff::advance(root, writer, tip, until.parse()?, tape.as_ref())?
        }
        ("offer", [file]) => handoff::offer(root, Path::new(file))?,
        ("commit", [writer, boundary, receipt]) => {
            let confirmed = handoff::commit(root, writer, boundary.parse()?, receipt)?;
            json!({"version":1, "confirmed":confirmed})
        }
        ("export", [file]) => handoff::export(root, Path::new(file))?,
        _ => return Err("Expected bootstrap NEW_DIR MEMBER GROUP WORLD_FILE, provision NEW_DIR CLUSTER [--players], serve DIR MEMBER GROUP A B C [--auto-failover [--client-port PORT CLUSTER]] [--tls IDENTITY_DIR], watch DIR MEMBER GROUP A B C PORT CLUSTER [--restart-ms MS] [--tls IDENTITY_DIR], client CLUSTER PORT_A PORT_B PORT_C [--tls IDENTITY_DIR], create NEW_DIR WORLD_FILE, inspect DIR, advance DIR WRITER TIP BOUNDARY [--tape WORLD_FILE], offer DIR NEW_FILE, commit DIR WRITER BOUNDARY RECEIPT or export DIR NEW_FILE".into()),
    };
    out["op"] = json!(op);
    out["ok"] = json!(true);
    Ok(out)
}
