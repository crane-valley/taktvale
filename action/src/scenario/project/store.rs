use super::*;
use crate::{Access, artifact};
use std::path::Path;
use taktvale_expedition::frontier::Recording;
use taktvale_host::project::{Failure, Report, Request, Target};
use taktvale_settlement::Plan;

pub(super) trait Source: Replay {
    type Prefix: Target;
    fn prefix(self, through: u32) -> Result<Self::Prefix, Fault>;
}

impl Source for Expedition {
    type Prefix = Recording;
    fn prefix(self, through: u32) -> Result<Recording, Fault> {
        Self::prefix(self, through)
    }
}

impl Source for Settlement {
    type Prefix = Plan;
    fn prefix(self, through: u32) -> Result<Plan, Fault> {
        Self::prefix(self, through)
    }
}

pub(super) struct Operation<'a> {
    root: &'a Path,
    approval: Option<String>,
}

impl<'a> Operation<'a> {
    pub(super) fn parse(args: &'a [String], access: &'a Access) -> Result<Self, Fault> {
        let (root, approval) = match (args, access) {
            ([op, root], Access::ReadOnly | Access::Direct) if op == "recover" => (root, None),
            ([op, root, id], Access::Direct) if op == "write" && artifact::valid_id(id) => {
                (root, Some(id.clone()))
            }
            ([op], Access::Store { root, grant }) if matches!(op.as_str(), "recover" | "write") => {
                let approval = if op == "write" {
                    Some(grant.take().ok_or_else(|| Fault::new("write_denied"))?)
                } else {
                    None
                };
                (root, approval)
            }
            ([op, ..], _) if op == "write" => return Err(Fault::new("write_denied")),
            _ => return Err(Fault::new("usage")),
        };

        Ok(Self {
            root: Path::new(root),
            approval,
        })
    }

    pub(super) fn execute<R: Source>(self, request: &Value) -> Result<(u8, Value), Fault> {
        let boundary = |key: &str| {
            request[key]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| Fault::at("invalid_boundary", key))
        };
        let from = boundary("from")?;
        let through = boundary("through")?;
        if from > through {
            return Err(Fault::new("invalid_range"));
        }

        if through > R::MAX {
            return Err(Fault::at("invalid_boundary", "through"));
        }
        let source = Run::<R>::open(&request["observed"], "observed")?;
        let verified = source.replay.verified_inputs();
        let target = source.replay.prefix(through)?;
        let report = target.project(Request {
            root: self.root,
            from,
            revision: &source.revision,
            approval: self.approval.as_deref(),
        });
        let (code, mut value) = match report {
            Ok(report) => {
                let code = match &report {
                    Report::Ready { .. } | Report::Selected { .. } | Report::Applied { .. } => 0,
                    Report::Refused { .. } => 4,
                    Report::Partial { .. } | Report::Uncertain { .. } => 5,
                };
                (code, json!(report))
            }
            Err(Failure::Source(code)) => return Err(Fault::new(code)),
            Err(Failure::Store(reason)) => (5, json!({"outcome":"unavailable","reason":reason})),
        };
        value["operation"] = json!(if self.approval.is_some() {
            "write"
        } else {
            "recover"
        });
        value["game"] = json!(R::GAME);
        value["version"] = json!(1);
        value["revision"] = json!(source.revision);
        value["source"] = json!(source.kind);
        value["from"] = json!(from);
        value["through"] = json!(through);
        value["requester"] = json!("unknown");
        value["work"] =
            json!({"source_oldest":0,"source_through":through,"save_verified_inputs":verified});
        Ok((code, value))
    }
}
