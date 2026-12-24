//! Authorize the verified player on the owner. Never forward the internal
//! four-lane decision or the rest of the roster in a player's receipt.
use super::super::{
    replica::Replica,
    roster::{Admission, Grant},
};
use super::{Answer, Change, Network, Request, Result, Value, json};

impl Grant {
    fn permits(self, request: &Request) -> bool {
        match (self, request) {
            (Self::Disabled {}, _) => false,
            (_, Request::Status) => true,
            (Self::Observer { export } | Self::Player { export, .. }, Request::Export) => export,
            (
                Self::Player { seat, .. },
                Request::Input {
                    seat: requested, ..
                },
            ) => seat == *requested,
            _ => false,
        }
    }
}

impl Network {
    fn player_status(&self, r: &Replica, player: usize) -> Value {
        json!({
            "member":self.me, "cluster":r.cluster, "head":r.active.head, "slots":r.len(),
            "owner":r.active.owner, "boundary":r.active.tape.expedition().tick,
            "world":{"digest":r.active.tape.digest()}, "transport":self.transport.name(),
            "profile":"players", "player":format!("player-{}", player + 1),
            "grant":r.active.roster.unwrap_or_default().0[player],
        })
    }

    pub(super) fn player_request(
        &self,
        player: usize,
        at: &str,
        request: Request,
    ) -> Result<Answer> {
        {
            let r = self.local()?;
            if r.active.owner != self.me || r.active.head != at || r.pending() {
                return Ok(Answer::Retry);
            }
            if !r.active.roster.unwrap_or_default().0[player].permits(&request) {
                return Ok(Answer::Rejected("access_denied".into()));
            }
        }
        // A client may contact a partitioned former owner directly. A read
        // needs a second matching voter without a later accepted decision.
        // Recheck this prefix after the RPC without locking across the call.
        if !self.confirm_grants(at) {
            return Ok(Answer::Retry);
        }
        let mut r = self.local()?;
        if r.active.head != at || r.pending() {
            return Ok(Answer::Retry);
        }
        let mut result = json!({"local":self.player_status(&r, player)});
        match request {
            Request::Status => {}
            Request::Export => result["world_save"] = json!(r.active.tape),
            Request::Input { head, seat, code } => {
                result["input"] = json!({"head":head,"seat":seat,"code":code});
                match r.admit(player, &head, seat, code) {
                    Err(e) => return Ok(Answer::Rejected(e.to_string())),
                    Ok(Admission::Pending) => {
                        result["applied"] = json!(false);
                        result["outcome"] = json!("pending");
                    }
                    Ok(Admission::Duplicate(tip)) => {
                        result["applied"] = json!(true);
                        result["outcome"] = json!("duplicate");
                        result["head"] = json!(tip);
                    }
                    Ok(Admission::Complete(codes)) => {
                        drop(r);
                        let mut receipt = match self.commit_request(at, Change::Step(codes)) {
                            Answer::Done(receipt) => receipt,
                            other => return Ok(other),
                        };
                        let current = self.local()?;
                        if current.active.head != receipt["head"] {
                            return Ok(Answer::Retry);
                        }
                        result["local"] = self.player_status(&current, player);
                        for key in ["applied", "outcome", "head"] {
                            result[key] = receipt[key].take();
                        }
                    }
                }
            }
            _ => return Ok(Answer::Rejected("access_denied".into())),
        }
        Ok(Answer::Done(result))
    }
}
