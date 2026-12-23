//! The client port is separate from the voter listener. A client may
//! submit game input to the owner, never promises, votes or claims.
pub mod client;

use super::{
    Change, Member, Result,
    network::{self, Network},
};
use crate::party::configure;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{net::TcpStream, time::Duration};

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
    pub(super) fn client_request(&self, mut stream: TcpStream) -> Result<()> {
        configure(&stream)?;
        let frame: Frame<Call> = network::read(&mut stream, REQUEST, Duration::from_secs(2))?;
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
            Call::Execute { at, request } => self.dispatch(&at, request)?,
        };
        network::write(&mut stream, &Frame::new(&cluster, self.me, reply), RESPONSE)
    }

    fn dispatch(&self, at: &str, request: Request) -> Result<Answer> {
        let r = self.local()?;
        if r.active.owner != self.me || r.active.head != at {
            return Ok(Answer::Retry);
        }
        let Request::Propose { head, change } = request else {
            let mut result = json!({"local":self.snapshot(&r)?});
            if matches!(request, Request::Export) {
                result["world_save"] = json!(r.active.tape);
            }
            return Ok(Answer::Done(result));
        };
        let prior = match r.routed_retry(&head, change) {
            Ok(prior) => prior,
            Err(e) => return Ok(Answer::Rejected(e.to_string())),
        };
        drop(r);
        // If discovery raced another writer, the original request must
        // go through the history check again, even after a lost reply.
        let mut result = if let Some(receipt) = prior {
            receipt
        } else {
            match self.propose(at, change) {
                Ok(receipt) if receipt["applied"] == true => receipt,
                Ok(_) => return Ok(Answer::Retry),
                Err(e) => {
                    let reason = e.to_string();
                    return Ok(match reason.as_str() {
                        "no_quorum" | "preempted" | "uncertain_vote" | "stale_head"
                        | "wrong_owner" | "restart_voter" => Answer::Retry,
                        _ => Answer::Rejected(reason),
                    });
                }
            }
        };
        let current = self.local()?;
        result["local"] = self.snapshot(&current)?;
        Ok(Answer::Done(result))
    }
}
