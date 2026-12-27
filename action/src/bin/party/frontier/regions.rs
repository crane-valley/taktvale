#[path = "regions/watch.rs"]
mod watch;

use super::{MAX_WORLD_SAVE, Path, Result, Value, json, read};
use taktvale_action::frontier::world::{WorldSave, handoff};

fn world(file: &str) -> Result<WorldSave> {
    Ok(WorldSave::read(&read(Path::new(file), MAX_WORLD_SAVE)?)?)
}

fn split_tls(args: &[String]) -> (&[String], Option<&Path>, Option<&Path>) {
    match args {
        [rest @ .., flag, dir, opts, voters] if flag == "--tls" && opts == "--voters" => {
            (rest, Some(Path::new(dir)), Some(Path::new(voters)))
        }
        [rest @ .., flag, dir] if flag == "--tls" => (rest, Some(Path::new(dir)), None),
        _ => (args, None, None),
    }
}

#[cfg(feature = "region-tls")]
fn trust_service(op: &str, root: &Path, params: &[String]) -> Result<Value> {
    let (params, interval) = match params {
        [args @ .., flag, value] if flag == "--poll-ms" => (args, value.parse()?),
        _ => (params, 2000),
    };
    let input = std::io::stdin().lock();
    let output = std::io::stdout().lock();
    let result = match params {
        [port, keys] if op == "trust-follow" => handoff::quorum::follow_trust(
            root,
            port.parse()?,
            Path::new(keys),
            interval,
            input,
            output,
        ),
        [one, two, three, keys] if op == "trust-manager" => handoff::quorum::serve_manager(
            root,
            [one.parse()?, two.parse()?, three.parse()?],
            Path::new(keys),
            interval,
            input,
            output,
        ),
        [a, b, c, keys, one, two, three] if op == "trust-bridge" => handoff::quorum::bridge_trust(
            root,
            [a.parse()?, b.parse()?, c.parse()?],
            Path::new(keys),
            [one.parse()?, two.parse()?, three.parse()?],
            interval,
            input,
            output,
        ),
        [one, two, three, keys] if matches!(op, "trust-follow" | "trust-replicate") => {
            let ports = [one.parse()?, two.parse()?, three.parse()?];
            let serve = if op == "trust-follow" {
                handoff::quorum::follow_redundant_trust
            } else {
                handoff::quorum::replicate_trust
            };
            serve(root, ports, Path::new(keys), interval, input, output)
        }
        _ => {
            return Err(
                "Expected trust service routes and identity followed by [--poll-ms MS]".into(),
            );
        }
    }?;
    Ok(result)
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [op, dir, rest @ ..] = args else {
        return Err("Expected regions OP DIR ...".into());
    };
    let root = Path::new(dir);
    let mut out = match (op.as_str(), rest) {
        ("create", [seed]) => handoff::create(root, world(seed)?)?,
        #[cfg(feature = "region-tls")]
        ("pool-create", [seed, count, a, b, c]) => handoff::quorum::membership::create(
            root, world(seed)?, count.parse()?, [a.parse()?, b.parse()?, c.parse()?],
        )?,
        #[cfg(feature = "region-tls")]
        ("pool-serve", [port, options @ ..]) => {
            let sponsor = match options {
                [] => None,
                [flag, id] if flag == "--sponsor" => Some(id.parse()?),
                _ => return Err("Expected pool-serve SERVER_DIR PORT [--sponsor ID]".into()),
            };
            handoff::quorum::membership::serve(
                root, port.parse()?, sponsor, std::io::stdin().lock(), std::io::stdout().lock(),
            )?
        }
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
        ("renew", [cluster, subject, trusted]) => {
            handoff::quorum::renew_identity(root, cluster, subject, Path::new(trusted))?
        }
        ("trust", [cluster, trusted]) => {
            handoff::quorum::create_voter_trust(root, cluster, Path::new(trusted))?
        }
        #[cfg(feature = "region-tls")]
        ("trust-keys", [source, count]) => {
            handoff::quorum::provision_distribution(root, Path::new(source), count.parse()?)?
        }
        #[cfg(feature = "region-tls")]
        ("trust-publish", [port, keys]) => handoff::quorum::publish_trust(
            root,
            port.parse()?,
            Path::new(keys),
            std::io::stdin().lock(),
            std::io::stdout().lock(),
        )?,
        #[cfg(feature = "region-tls")]
        ("trust-keys", [source, count, flag]) if flag == "--redundant" => {
            handoff::quorum::provision_redundant_distribution(
                root, Path::new(source), count.parse()?,
            )?
        }
        #[cfg(feature = "region-tls")]
        ("trust-keys", [source, count, flag]) if flag == "--managed" => {
            handoff::quorum::provision_managed_distribution(
                root, Path::new(source), count.parse()?,
            )?
        }
        #[cfg(feature = "region-tls")]
        ("trust-admin", [a, b, c, args @ ..]) => {
            let ports = [a.parse()?, b.parse()?, c.parse()?];
            match args {
                [inspect] if inspect == "inspect" => handoff::quorum::inspect_authority(root, ports)?,
                [cmd, revision, digest, path] if cmd == "checkpoint" => {
                    handoff::quorum::checkpoint_authority(
                        root, ports, revision.parse()?, digest, Path::new(path),
                    )?
                }
                [revision, digest, member, options @ ..] => {
                    let install = match options {
                        [revoke] if revoke == "revoke" => None,
                        [slot, file] => Some((slot.parse()?, Path::new(file))),
                        _ => return Err("Expected revoke or SLOT REPORT".into()),
                    };
                    handoff::quorum::administer_trust(
                        root, ports, revision.parse()?, digest, member, install,
                    )?
                }
                _ => return Err("Expected inspect, checkpoint REVISION DIGEST NEW_DIR or REVISION DIGEST MEMBER revoke|SLOT REPORT".into()),
            }
        }
        #[cfg(feature = "region-tls")]
        ("trust-follow" | "trust-replicate" | "trust-manager" | "trust-bridge", params) => {
            trust_service(op, root, params)?
        }
        #[cfg(not(feature = "region-tls"))]
        ("pool-create" | "pool-serve" | "trust-keys" | "trust-publish" | "trust-follow" | "trust-replicate" | "trust-manager" | "trust-admin" | "trust-bridge", _) => {
            return Err("region_tls_not_built".into());
        }
        ("voter", [revision, member, op]) if op == "revoke" => {
            handoff::quorum::change_voter_trust(root, revision.parse()?, member, None)?
        }
        ("voter", [revision, member, slot, report]) => handoff::quorum::change_voter_trust(
            root,
            revision.parse()?,
            member,
            Some((slot.parse()?, Path::new(report))),
        )?,
        ("client", [a, b, c, options @ ..]) => {
            let (extra, identity, voters) = split_tls(options);
            if !extra.is_empty() {
                return Err("Expected [--tls IDENTITY_DIR [--voters TRUST_DIR]]".into());
            }
            let ports = [a.parse()?, b.parse()?, c.parse()?];
            let mut client = match identity {
                Some(path) => {
                    handoff::quorum::RegionClient::authenticated_group(dir, ports, path, voters)?
                }
                None => handoff::quorum::RegionClient::new(dir, ports)?,
            };
            client.run(std::io::stdin().lock(), std::io::stdout().lock())?
        }
        ("watch", [member, group, a, b, c, port, cluster, options @ ..]) => watch::run(
            root, member, group, [a.parse()?, b.parse()?, c.parse()?],
            port.parse()?, cluster, options,
        )?,
        ("serve", [member, group, a, b, c, options @ ..]) => {
            let (mode, tls, voters) = split_tls(options);
            let (auto_failover, client) = match mode {
                [] => (false, None),
                [flag] if flag == "--auto-failover" => (true, None),
                [auto, flag, port, cluster] if auto == "--auto-failover" && flag == "--client-port" =>
                    (true, Some((port.parse()?, cluster.as_str()))),
                _ => return Err("Expected [--auto-failover [--client-port PORT CLUSTER]] [--tls IDENTITY_DIR [--voters TRUST_DIR]]".into()),
            };
            handoff::quorum::serve_group(
                root, member, group, [a.parse()?, b.parse()?, c.parse()?],
                handoff::quorum::ServeOptions { auto_failover, client, tls },
                voters, (std::io::stdin().lock(), std::io::stdout().lock()),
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
        _ => return Err("Expected pool-create NEW_DIR WORLD_FILE COUNT A B C, pool-serve SERVER_DIR PORT [--sponsor ID], bootstrap NEW_DIR MEMBER GROUP WORLD_FILE, provision NEW_DIR CLUSTER [--players], renew NEW_DIR CLUSTER SUBJECT TRUSTED_DIR, trust NEW_DIR CLUSTER TRUSTED_DIR, trust-keys NEW_DIR SOURCE HOST_COUNT [--redundant|--managed], trust-manager STATE M1 M2 M3 MANAGER_DIR [--poll-ms MS], trust-admin OPERATOR_DIR M1 M2 M3 inspect|checkpoint REVISION DIGEST NEW_DIR|REVISION DIGEST MEMBER revoke|SLOT REPORT, trust-bridge READER_DIR M1 M2 M3 FORWARDER_DIR P1 P2 P3 [--poll-ms MS], trust-publish SOURCE_OR_REPLICA PORT PUBLISHER_DIR, trust-replicate SOURCE PORT_1 PORT_2 PORT_3 FORWARDER_DIR [--poll-ms MS], trust-follow MIRROR PORT_1 [PORT_2 PORT_3] HOST_DIR [--poll-ms MS], voter TRUST_DIR REVISION MEMBER revoke|SLOT REPORT, serve DIR MEMBER GROUP A B C [--auto-failover [--client-port PORT CLUSTER]] [--tls IDENTITY_DIR [--voters TRUST_DIR]], watch DIR MEMBER GROUP A B C PORT CLUSTER [--restart-ms MS] [--tls IDENTITY_DIR [--voters TRUST_DIR]], client CLUSTER PORT_A PORT_B PORT_C [--tls IDENTITY_DIR [--voters TRUST_DIR]], create NEW_DIR WORLD_FILE, inspect DIR, advance DIR WRITER TIP BOUNDARY [--tape WORLD_FILE], offer DIR NEW_FILE, commit DIR WRITER BOUNDARY RECEIPT or export DIR NEW_FILE".into()),
    };
    out["op"] = json!(op);
    out["ok"] = json!(true);
    Ok(out)
}
