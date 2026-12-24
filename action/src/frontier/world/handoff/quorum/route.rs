//! The client port is separate from the voter listener. A client may
//! submit game input to the owner, never promises, votes or claims.
pub mod client;
#[cfg(feature = "region-tls")]
mod players;

use super::{
    Change, Member, Result, Roster,
    network::Network,
    transport::{Endpoint, Peer},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::TcpStream;

const BUILD: &str = env!("ACTION_SOURCE");
const REQUEST: usize = 8192;
const RESPONSE: usize = 1 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame<T> {
    version: u8,
    cluster: String,
    build: String,
    member: Member,
    body: T,
}

impl<T> Frame<T> {
    fn new(cluster: &str, member: Member, body: T) -> Self {
        Self {
            version: 1,
            cluster: cluster.to_owned(),
            build: BUILD.to_owned(),
            member,
            body,
        }
    }

    fn matches(&self, cluster: &str, member: Member) -> bool {
        self.version == 1 && self.cluster == cluster && self.build == BUILD && self.member == member
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Status,
    Export,
    Propose { head: String, change: Change },
    Roster { head: String, grants: Roster },
    Input { head: String, seat: u8, code: u8 },
}

impl Request {
    fn proposal(&self) -> Option<(&str, Change)> {
        match self {
            Self::Propose { head, change } => Some((head, *change)),
            Self::Roster { head, grants } => Some((head, Change::Roster(*grants))),
            _ => None,
        }
    }

    fn permitted(&self, peer: Peer) -> bool {
        let controller = matches!(
            self,
            Self::Status
                | Self::Export
                | Self::Propose {
                    change: Change::Step(_) | Change::Advance(_),
                    ..
                }
        );
        match peer {
            Peer::Loopback => controller,
            #[cfg(feature = "region-tls")]
            Peer::Controller => controller,
            #[cfg(feature = "region-tls")]
            Peer::Steward => matches!(self, Self::Status | Self::Export | Self::Roster { .. }),
            _ => false,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Call {
    Locate,
    Execute { at: String, request: Request },
}

#[derive(Serialize, Deserialize, Eq, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
struct Position {
    head: String,
    slots: usize,
    owner: Member,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Answer {
    Here(Position),
    Done(Value),
    Retry,
    Rejected(String),
}

impl Network {
    pub(super) fn client_request(&self, tcp: TcpStream) -> Result<()> {
        let mut stream = self.transport.accept(tcp, Endpoint::Client)?;
        let frame: Frame<Call> = stream.read(REQUEST)?;
        let cluster = self.local()?.cluster.clone();
        if !frame.matches(&cluster, self.me) {
            return Err(super::invalid("wrong_endpoint"));
        }
        let reply = match frame.body {
            Call::Locate => {
                let r = self.local()?;
                Answer::Here(Position {
                    head: r.active.head.clone(),
                    slots: r.len(),
                    owner: r.active.owner,
                })
            }
            Call::Execute { at, request } => self.dispatch(stream.peer, &at, request)?,
        };
        stream.reply(&Frame::new(&cluster, self.me, reply), RESPONSE)
    }

    fn dispatch(&self, peer: Peer, at: &str, request: Request) -> Result<Answer> {
        #[cfg(feature = "region-tls")]
        if let Peer::Player(player) = peer {
            return self.player_request(player, at, request);
        }
        if !request.permitted(peer) {
            return Ok(Answer::Rejected("access_denied".into()));
        }
        let r = self.local()?;
        if r.active.owner != self.me || r.active.head != at {
            return Ok(Answer::Retry);
        }
        let Some((head, change)) = request.proposal() else {
            let mut result = json!({"local":self.snapshot(&r)?});
            if matches!(request, Request::Export) {
                result["world_save"] = json!(r.active.tape);
            }
            return Ok(Answer::Done(result));
        };
        let prior = match r.routed_retry(head, change) {
            Ok(prior) => prior,
            Err(e) => return Ok(Answer::Rejected(e.to_string())),
        };
        drop(r);
        // If discovery raced another writer, the original request must
        // go through the history check again, even after a lost reply.
        let mut result = if let Some(receipt) = prior {
            receipt
        } else {
            match self.commit_request(at, change) {
                Answer::Done(receipt) => receipt,
                other => return Ok(other),
            }
        };
        let current = self.local()?;
        result["local"] = self.snapshot(&current)?;
        Ok(Answer::Done(result))
    }

    fn commit_request(&self, at: &str, change: Change) -> Answer {
        match self.propose(at, change) {
            Ok(receipt) if receipt["applied"] == true => Answer::Done(receipt),
            Ok(_) => Answer::Retry,
            Err(e) => {
                let reason = e.to_string();
                match reason.as_str() {
                    "no_quorum" | "preempted" | "uncertain_vote" | "stale_head" | "wrong_owner"
                    | "restart_voter" => Answer::Retry,
                    _ => Answer::Rejected(reason),
                }
            }
        }
    }
}
