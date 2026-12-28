use super::super::{MAX_SLOTS, digest, replica::Chosen, transport::Transport};
use super::{Answer, Call, Change, Frame, Member, Position, REQUEST, RESPONSE, Request};
use crate::party::{address, invalid};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Result, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const PROBE: Duration = Duration::from_millis(200);
const BACKOFF: Duration = Duration::from_millis(125);
const ATTEMPT: Duration = Duration::from_secs(3);
const BUDGET: Duration = Duration::from_secs(15);

/// A regional input stream pinned to one seed and three trusted client
/// endpoints. Only a proposal receipt confirms a write.
pub struct RegionClient {
    cluster: String,
    ports: [u16; 3],
    last: Option<Member>,
    observed: Option<Position>,
    switches: u64,
    transport: Transport,
    identity: Option<PathBuf>,
    voters: Option<PathBuf>,
    locked: bool,
}

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Local {
    Reauthenticate { slot: std::num::NonZeroU32 },
}

fn remaining(end: Instant) -> Result<Duration> {
    end.checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| invalid("route_timeout"))
}

impl RegionClient {
    pub fn new(cluster: &str, ports: [u16; 3]) -> Result<Self> {
        if !digest(cluster) || ports.contains(&0) || (0..3).any(|n| ports[..n].contains(&ports[n]))
        {
            return Err(invalid("invalid_client_routes"));
        }
        Ok(Self {
            cluster: cluster.to_owned(),
            ports,
            last: None,
            observed: None,
            switches: 0,
            transport: Transport::Loopback,
            identity: None,
            voters: None,
            locked: false,
        })
    }

    /// Require mutual TLS for discovery, dispatch and retries across all routes.
    pub fn authenticated(cluster: &str, ports: [u16; 3], identity: &Path) -> Result<Self> {
        Self::authenticated_group(cluster, ports, identity, None)
    }

    /// With a voter directory, require that policy on every connection.
    pub fn authenticated_group(
        cluster: &str,
        ports: [u16; 3],
        identity: &Path,
        voters: Option<&Path>,
    ) -> Result<Self> {
        let mut client = Self::new(cluster, ports)?;
        client.transport = Transport::configured(identity, cluster, None, voters)?;
        client.voters = voters.map(crate::publication::directory).transpose()?;
        client.identity = Some(crate::publication::directory(identity)?);
        Ok(client)
    }

    /// Prove possession of another key for this subject on fresh connections.
    /// Only local numeric subdirectories may be selected. On failure explicit
    /// reauthentication is required before the command pipe can be used again.
    pub fn reauthenticate(&mut self, slot: std::num::NonZeroU32) -> Result<Value> {
        if !self.transport.players() {
            return Err(invalid("access_denied"));
        }
        let base = self
            .identity
            .as_ref()
            .ok_or_else(|| invalid("identity_required"))?;
        self.locked = true;
        let replacement = Transport::configured(
            &base.join(slot.to_string()),
            &self.cluster,
            None,
            self.voters.as_deref(),
        )?;
        self.transport.check_replacement(&replacement)?;
        let mut candidate = Self {
            cluster: self.cluster.clone(),
            ports: self.ports,
            last: self.last,
            observed: self.observed.clone(),
            switches: self.switches,
            transport: replacement,
            identity: self.identity.clone(),
            voters: self.voters.clone(),
            locked: false,
        };
        let mut result = candidate.send(Request::Status, BUDGET)?;
        result["op"] = json!("reauthenticate");
        result["slot"] = json!(slot);
        *self = candidate;
        Ok(result)
    }

    fn call(&self, member: Member, body: Call, end: Instant) -> Result<Answer> {
        let address = address(self.ports[member as usize]);
        let tcp = TcpStream::connect_timeout(&address.into(), PROBE.min(remaining(end)?))?;
        let mut stream = self
            .transport
            .connect(tcp, member, end.min(Instant::now() + PROBE))?;
        stream.request(&Frame::new(&self.cluster, member, body), REQUEST, end)?;
        let reply: Frame<Answer> = stream.read(RESPONSE)?;
        if !reply.matches(&self.cluster, member) {
            return Err(invalid("wrong_endpoint"));
        }
        Ok(reply.body)
    }

    fn current(&self, view: &Position) -> bool {
        view.slots <= MAX_SLOTS
            && digest(&view.head)
            && (view.slots != 0 || view.head == self.cluster)
            && self
                .observed
                .as_ref()
                .is_none_or(|prior| view.slots > prior.slots || view == prior)
    }

    fn receipt(&self, result: &Value, at: &Position, request: &Request) -> Option<Position> {
        let local = result.get("local")?;
        if self.transport.players() && local["profile"] != "players" {
            return None;
        }
        if let Some(player) = self.transport.local_player()
            && local["player"] != format!("player-{}", player + 1)
        {
            return None;
        }
        let current = Position {
            slots: local["slots"].as_u64()?.try_into().ok()?,
            owner: serde_json::from_value(local["owner"].clone()).ok()?,
            head: local["head"].as_str()?.to_owned(),
        };
        if local["member"] != json!(at.owner)
            || local["cluster"] != self.cluster
            || !self.current(&current)
            || (current.slots <= at.slots && &current != at)
        {
            return None;
        }
        match request {
            Request::Propose { .. } | Request::Roster { .. } | Request::Revoke { .. } => {
                let chosen: Chosen = serde_json::from_value(result["chosen"].clone()).ok()?;
                if result["applied"] != true
                    || chosen.vote.entry.change != request.proposal()?.1
                    || result["head"] != chosen.vote.entry.head()
                    || !matches!(result["outcome"].as_str(), Some("duplicate" | "committed"))
                {
                    return None;
                }
            }
            Request::Input { head, seat, code } => {
                let valid = match result["outcome"].as_str()? {
                    "pending" => {
                        &current == at && result["applied"] == false && result.get("head").is_none()
                    }
                    "committed" => {
                        result["applied"] == true
                            && current.slots == at.slots + 1
                            && result["head"] == current.head
                            && current.head != at.head
                    }
                    "duplicate" => {
                        result["applied"] == true
                            && current.slots > 0
                            && result["head"] != *head
                            && digest(result["head"].as_str()?)
                    }
                    _ => false,
                };
                if !valid
                    || self.transport.local_player().is_none()
                    || result["input"] != json!({"head":head,"seat":seat,"code":code})
                    || local["grant"]["role"] != "player"
                    || local["grant"]["seat"] != *seat
                {
                    return None;
                }
            }
            Request::Export
                if result["world_save"]["digest"] != local["world"]["digest"]
                    || !result["world_save"]["digest"].is_string() =>
            {
                return None;
            }
            _ => {}
        }
        Some(current)
    }

    // Discovery is a routing hint. The owner must also check this exact
    // head under its voter lock and obtain two accepts for a new input.
    fn locate(&self, end: Instant) -> Option<Position> {
        let first = self.last.unwrap_or(Member::A);
        let [b, c] = first.peers();
        let mut reports: Vec<(Member, Position)> = Vec::with_capacity(3);
        for peer in [first, b, c] {
            let probe = if self.transport.players() {
                Duration::from_secs(1)
            } else {
                PROBE
            };
            let until = end.min(Instant::now() + probe);
            let Ok(Answer::Here(view)) = self.call(peer, Call::Locate, until) else {
                continue;
            };
            if !self.current(&view) {
                continue;
            }
            if reports.iter().any(|(other, known)| {
                known == &view && (peer == view.owner || *other == view.owner)
            }) && reports.iter().all(|(_, known)| known.slots <= view.slots)
            {
                return Some(view);
            }
            reports.push((peer, view));
        }
        None
    }

    fn send(&mut self, request: Request, budget: Duration) -> Result<Value> {
        if self.locked {
            return Err(invalid("reauthentication_required"));
        }
        if let Some((head, change)) = request.proposal()
            && (!digest(head) || change == Change::Claim)
        {
            return Err(invalid("invalid_proposal"));
        }
        if let Request::Input { head, .. } = &request
            && !digest(head)
        {
            return Err(invalid("invalid_input"));
        }
        let end = Instant::now() + budget;
        let mut attempts = 0u32;
        while Instant::now() < end {
            if let Some(view) = self.locate(end) {
                let member = view.owner;
                let call = Call::Execute {
                    at: view.head.clone(),
                    request: request.clone(),
                };
                attempts += 1;
                match self.call(member, call, end.min(Instant::now() + ATTEMPT)) {
                    Ok(Answer::Done(mut result))
                        if let Some(current) = self.receipt(&result, &view, &request) =>
                    {
                        self.observed = Some(current);
                        if self.last.is_some_and(|prior| prior != member) {
                            self.switches = self.switches.saturating_add(1);
                        }
                        self.last = Some(member);
                        result["route"] = json!({
                            "member":member, "port":self.ports[member as usize],
                            "switches":self.switches, "attempts":attempts,
                            "transport":self.transport.name()
                        });
                        if let Some(trust) = self.transport.trust_status() {
                            result["route"]["voter_trust"] = trust;
                        }
                        return Ok(result);
                    }
                    Ok(Answer::Rejected(reason)) => return Err(std::io::Error::other(reason)),
                    _ => {}
                }
            }
            thread::sleep(BACKOFF.min(end.saturating_duration_since(Instant::now())));
        }
        if attempts > 0 && !matches!(request, Request::Status | Request::Export) {
            return Err(invalid("uncertain_input"));
        }
        Err(invalid("no_route"))
    }

    /// Send one bounded JSON command. A pending player input has no receipt.
    /// Retry its original bytes, including after an uncertain outcome or restart.
    pub fn request(&mut self, bytes: &[u8]) -> Result<Value> {
        if bytes.len() > 4096 {
            return Err(invalid("command_limit"));
        }
        if let Ok(Local::Reauthenticate { slot }) = serde_json::from_slice(bytes) {
            return self.reauthenticate(slot);
        }
        let request = serde_json::from_slice(bytes).map_err(|_| invalid("invalid_command"))?;
        self.send(request, BUDGET)
    }

    pub fn run(&mut self, mut input: impl BufRead, mut output: impl Write) -> Result<Value> {
        let mut ready = self.send(Request::Status, BUDGET)?;
        ready["version"] = json!(1);
        ready["ok"] = json!(true);
        ready["op"] = json!("ready");
        writeln!(output, "{ready}")?;
        output.flush()?;
        loop {
            let mut bytes = vec![];
            if input.by_ref().take(4097).read_until(b'\n', &mut bytes)? == 0 {
                return Ok(json!({"version":1,"switches":self.switches}));
            }
            if bytes.len() > 4096 {
                return Err(invalid("command_limit"));
            }
            let mut response = match self.request(&bytes) {
                Ok(mut v) => {
                    v["ok"] = json!(true);
                    v
                }
                Err(e) => json!({"ok":false, "message":e.to_string()}),
            };
            response["version"] = json!(1);
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
}
