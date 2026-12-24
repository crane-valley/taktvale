use super::{
    Change, Member, Result, WorldSave, invalid,
    network::{Action, Network, Reply},
    replica::{Ballot, Chosen, Replica, Round, Vote},
};
use crate::party::address;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    net::TcpListener,
    path::Path,
    time::Duration,
};

/// Start one fixed voter from the common seed. Never recreate lost voting
/// state under the same group and member identity.
pub fn bootstrap(dir: &Path, member: &str, group: &str, seed: WorldSave) -> Result<Value> {
    let replica = Replica::bootstrap(dir, Member::parse(member)?, group, seed)?;
    Ok(json!({"version":1,"local":replica.status()}))
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Status,
    Export,
    Sync,
    Propose { head: String, change: Change },
    Certificate { head: String, update: super::Update },
}

#[derive(Clone)]
pub(super) enum Plan {
    Command(Change),
    Takeover(Member),
    Recover(Member),
}

impl Plan {
    fn targets(&self, peer: Member) -> bool {
        match self {
            Self::Command(_) => true,
            Self::Takeover(witness) | Self::Recover(witness) => *witness == peer,
        }
    }
}

impl Network {
    fn majority(&self, parent: &str, ballot: Ballot, plan: &Plan) -> Result<(Member, Round)> {
        let action = Action::Prepare {
            parent: parent.to_owned(),
            ballot,
            takeover: matches!(plan, Plan::Takeover(_)),
        };
        for peer in self
            .me
            .peers()
            .into_iter()
            .filter(|&peer| plan.targets(peer))
        {
            let mut reply = self.ask(peer, action.clone());
            if matches!(plan, Plan::Command(_)) && matches!(reply, Ok(Reply::Refused)) {
                // Either prefix can be behind. Never replace the caller's
                // expected parent with a newer token to make a request pass.
                if self.refresh(peer).is_ok() {
                    reply = self.ask(peer, action.clone());
                } else {
                    let _ = self.pull(peer);
                    if self.local()?.active.head != parent {
                        return Err(invalid("stale_head"));
                    }
                }
            }
            if let Ok(Reply::Round(round)) = reply {
                if round.promised == Some(ballot) {
                    return Ok((peer, round));
                }
                if let Some(higher) = round.promised.filter(|b| *b > ballot) {
                    self.local()?.prepare(parent, higher)?;
                    return Err(invalid("preempted"));
                }
            }
        }
        Err(invalid("no_quorum"))
    }

    pub(super) fn propose(&self, parent: &str, change: Change) -> Result<Value> {
        let round = self
            .coordinator
            .lock()
            .map_err(|_| invalid("restart_voter"))?;
        if let Some(duplicate) = self.local()?.prior(parent, change.clone())? {
            return Ok(duplicate);
        }
        if let Change::Certificate(update) = &change {
            // Never recheck wall time when recovering an accepted value.
            self.transport.check_update(update)?;
        }
        let chosen = match self.decide(parent, Plan::Command(change.clone())) {
            Err(error) => {
                // A peer can teach us the requested decision while this
                // very attempt is in progress, including on crash recovery.
                return self.local()?.prior(parent, change)?.ok_or(error);
            }
            Ok(chosen) => chosen,
        };
        // The decision is durable. A silent notification target must not
        // serialize later inputs behind its connection.
        drop(round);
        let mut report = chosen.report(self.me, change, false);
        let notified: Vec<_> = self
            .me
            .peers()
            .into_iter()
            .filter(|&member| self.refresh(member).is_ok())
            .collect();
        report["notified"] = json!(notified);
        Ok(report)
    }

    pub(super) fn automate(&self, parent: &str, plan: Plan) -> Result<()> {
        let Ok(round) = self.coordinator.try_lock() else {
            return Ok(());
        };
        let chosen = self.decide(parent, plan)?;
        drop(round);
        // The third voter may be down. It pulls the suffix on rejoin.
        self.refresh(chosen.witness)
    }

    fn decide(&self, parent: &str, plan: Plan) -> Result<Chosen> {
        let (ballot, own) = self.local()?.start(parent)?;
        let (peer, other) = self.majority(parent, ballot, &plan)?;
        let entry = match own.select(other)? {
            Some(entry) => entry,
            None => {
                let change = match plan {
                    Plan::Command(change) => change,
                    Plan::Takeover(_) => Change::Claim,
                    Plan::Recover(_) => return Err(invalid("no_pending_vote")),
                };
                self.local()?.nominate(parent, change, peer)?
            }
        };
        let vote = Vote { ballot, entry };
        // A fresh crossing first reaches stable storage at its destination.
        // If a reply is lost the next round must consider that acceptance.
        if !matches!(
            self.ask(peer, Action::Accept(vote.clone())),
            Ok(Reply::Accepted)
        ) {
            return Err(invalid("uncertain_vote"));
        }
        let chosen = Chosen {
            vote,
            witness: peer,
        };
        {
            let mut replica = self.local()?;
            replica.accept(&chosen.vote)?;
            #[cfg(test)]
            crate::publication::faults::point("region-quorum", "majority")?;
            replica.learn(std::slice::from_ref(&chosen))?;
        }
        Ok(chosen)
    }

    fn control(&self, bytes: &[u8]) -> Result<Value> {
        let command: Control =
            serde_json::from_slice(bytes).map_err(|_| invalid("invalid_command"))?;
        match command {
            Control::Status => Ok(json!({})),
            Control::Export => {
                let replica = self.local()?;
                Ok(json!({"local":self.snapshot(&replica)?, "world_save":replica.active.tape}))
            }
            Control::Sync => {
                let sources: Vec<_> = self
                    .me
                    .peers()
                    .into_iter()
                    .filter(|&peer| self.pull(peer).is_ok())
                    .collect();
                if sources.is_empty() {
                    return Err(invalid("no_source"));
                }
                Ok(json!({"sources":sources}))
            }
            Control::Certificate { head, update } => {
                if !self.transport.players() {
                    return Err(invalid("access_denied"));
                }
                let change = Change::Certificate(update);
                let at = {
                    let r = self.local()?;
                    if r.active.owner != self.me {
                        return Err(invalid("wrong_owner"));
                    }
                    if let Some(prior) = r.routed_retry(&head, change.clone())? {
                        return Ok(prior);
                    }
                    r.active.head.clone()
                };
                self.propose(&at, change)
            }
            Control::Propose { head, change } => {
                if self.transport.players()
                    || matches!(change, Change::Roster(_) | Change::Certificate(_))
                {
                    return Err(invalid("access_denied"));
                }
                self.propose(&head, change)
            }
        }
    }

    fn status(&self) -> Result<Value> {
        let replica = self.local()?;
        self.snapshot(&replica)
    }

    fn supervise(&self, mut input: impl BufRead, mut output: impl Write) -> Result<Value> {
        let ready = json!({"version":1,"ok":true,"op":"ready","local":self.status()?});
        writeln!(output, "{ready}")?;
        output.flush()?;
        loop {
            let mut bytes = vec![];
            if input.by_ref().take(4097).read_until(b'\n', &mut bytes)? == 0 {
                return Ok(json!({"version":1,"local":self.status()?}));
            }
            if bytes.len() > 4096 {
                return Err(invalid("command_limit"));
            }
            let mut response = match self.control(&bytes) {
                Ok(mut value) => {
                    value["ok"] = json!(true);
                    value
                }
                Err(e) => json!({"ok":false,"message":e.to_string()}),
            };
            response["version"] = json!(1);
            if response.get("local").is_none() {
                response["local"] = self.status()?;
            }
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
}

/// Serve peer requests while a single private JSON-lines supervisor is open.
pub fn serve(
    dir: &Path,
    member: &str,
    group: &str,
    ports: [u16; 3],
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    serve_with(
        dir,
        member,
        group,
        ports,
        ServeOptions::default(),
        input,
        output,
    )
}

/// Serve with automatic quorum takeover and catch-up on all three members.
pub fn serve_auto(
    dir: &Path,
    member: &str,
    group: &str,
    ports: [u16; 3],
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    serve_with(
        dir,
        member,
        group,
        ports,
        ServeOptions {
            auto_failover: true,
            ..Default::default()
        },
        input,
        output,
    )
}

/// Enable a separate trusted loopback endpoint for the regional client.
pub fn serve_routed(
    dir: &Path,
    member: &str,
    group: &str,
    ports: [u16; 3],
    endpoint: (u16, &str),
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    let options = ServeOptions {
        auto_failover: true,
        client: Some(endpoint),
        tls: None,
    };
    serve_with(dir, member, group, ports, options, input, output)
}

/// The client port is available only with automatic failover. An identity
/// directory selects mutual TLS for every listener and outgoing RPC.
#[derive(Default)]
pub struct ServeOptions<'a> {
    pub auto_failover: bool,
    pub client: Option<(u16, &'a str)>,
    pub tls: Option<&'a Path>,
}

/// Start both endpoints under one transport policy, including recovery traffic.
pub fn serve_with(
    dir: &Path,
    member: &str,
    group: &str,
    ports: [u16; 3],
    options: ServeOptions<'_>,
    input: impl BufRead,
    output: impl Write,
) -> Result<Value> {
    serve_group(dir, member, group, ports, options, None, (input, output))
}

/// Optionally require local voter trust on both listeners and every recovery RPC.
pub fn serve_group(
    dir: &Path,
    member: &str,
    group: &str,
    ports: [u16; 3],
    options: ServeOptions<'_>,
    voters: Option<&Path>,
    (input, output): (impl BufRead, impl Write),
) -> Result<Value> {
    let member = Member::parse(member)?;
    let replica = Replica::open(dir, member, group)?;
    if let Some((port, cluster)) = options.client {
        if !options.auto_failover || port == 0 || ports.contains(&port) {
            return Err(invalid("invalid_client_port"));
        }
        if replica.cluster != cluster {
            return Err(invalid("wrong_cluster"));
        }
    }
    let mut node = Network::configured(member, ports, replica, options.tls, voters)?;
    let voter = TcpListener::bind(address(ports[member as usize]))?;
    if options.auto_failover {
        node.watch = Some(Default::default());
    }
    if let Some((port, _)) = options.client {
        // The private control path can wait 20 seconds. Routed clients
        // need time to try another witness within one dispatch.
        node.peer_wait = Duration::from_secs(1);
        let client = TcpListener::bind(address(port))?;
        return node.listen(voter, || {
            node.listen_at(client, Network::client_request, || {
                node.supervise(input, output)
            })
        });
    }
    node.listen(voter, || node.supervise(input, output))
}
