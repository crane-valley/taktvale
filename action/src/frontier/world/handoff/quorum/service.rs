use super::{
    Change, Member, Result, WorldSave, invalid,
    network::{Action, Network, Reply},
    replica::{Ballot, Chosen, Replica, Round, Vote},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    path::Path,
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
}

impl Network {
    fn majority(&self, parent: &str, ballot: Ballot) -> Result<(Member, Round)> {
        let action = Action::Prepare {
            parent: parent.to_owned(),
            ballot,
        };
        for peer in self.me.peers() {
            let mut reply = self.ask(peer, action.clone());
            if matches!(reply, Ok(Reply::Refused)) {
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
        let (ballot, own) = {
            let mut replica = self.local()?;
            if let Some(duplicate) = replica.prior(parent, change)? {
                return Ok(duplicate);
            }
            replica.start(parent)?
        };
        match self.decide(parent, change, ballot, own) {
            Err(error) => {
                // A peer can teach us the requested decision while this
                // very attempt is in progress, including on crash recovery.
                self.local()?.prior(parent, change)?.ok_or(error)
            }
            result => result,
        }
    }

    fn decide(&self, parent: &str, change: Change, ballot: Ballot, own: Round) -> Result<Value> {
        let (peer, other) = self.majority(parent, ballot)?;
        let entry = match own.select(other)? {
            Some(entry) => entry,
            None => self.local()?.nominate(parent, change, peer)?,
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

    fn control(&self, bytes: &[u8]) -> Result<Value> {
        let command: Control =
            serde_json::from_slice(bytes).map_err(|_| invalid("invalid_command"))?;
        match command {
            Control::Status => Ok(json!({})),
            Control::Export => {
                let replica = self.local()?;
                Ok(json!({"local":replica.status(), "world_save":replica.active.tape}))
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
            Control::Propose { head, change } => self.propose(&head, change),
        }
    }

    fn supervise(&self, mut input: impl BufRead, mut output: impl Write) -> Result<Value> {
        let ready = json!({"version":1,"ok":true,"op":"ready","local":self.local()?.status()});
        writeln!(output, "{ready}")?;
        output.flush()?;
        loop {
            let mut bytes = vec![];
            if input.by_ref().take(4097).read_until(b'\n', &mut bytes)? == 0 {
                return Ok(json!({"version":1,"local":self.local()?.status()}));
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
                response["local"] = self.local()?.status();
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
    let member = Member::parse(member)?;
    let replica = Replica::open(dir, member, group)?;
    let node = Network::new(member, ports, replica)?;
    node.listen(|| node.supervise(input, output))
}
