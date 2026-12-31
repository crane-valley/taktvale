use crate::{
    journal::{Journal, World},
    publication::{Files, Reader, faults},
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{io, path::Path};

/// A whole history that may replace the shorter one in a stored world.
pub trait Proposal {
    type World: World;
    const GAME: &'static str;

    fn journal(&self) -> Result<Journal<Self::World>, Failure>;
    fn view(journal: &Journal<Self::World>) -> View;
    /// What the events after `stored` do, or why they may not be written.
    fn effects(
        stored: &Journal<Self::World>,
        proposed: &Journal<Self::World>,
    ) -> Result<Value, &'static str>;
}

/// What a game tells about one of its worlds.
pub struct View {
    pub state: String,
    pub trace: Option<String>,
    pub native: Value,
}

pub trait Target {
    fn project(&self, request: Request<'_>) -> Result<Report, Failure>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum Failure {
    Source(&'static str),
    Store(&'static str),
}

fn storage_reason(err: io::Error) -> &'static str {
    match err.kind() {
        io::ErrorKind::WouldBlock => "store_busy",
        io::ErrorKind::PermissionDenied => "store_denied",
        io::ErrorKind::NotFound => "store_incomplete",
        io::ErrorKind::Unsupported => "store_version",
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => "store_invalid",
        io::ErrorKind::StorageFull => "storage_full",
        _ => "store_unavailable",
    }
}

impl From<io::Error> for Failure {
    fn from(err: io::Error) -> Self {
        Self::Store(storage_reason(err))
    }
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Position {
    pub boundary: u64,
    pub tip: String,
    pub state: String,
    pub trace: Option<String>,
    pub native: Value,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Report {
    Ready {
        selected: Position,
        target: Position,
        effects: Value,
        approval: String,
    },
    Selected {
        selected: Position,
    },
    Partial {
        selected: Position,
    },
    Refused {
        selected: Position,
        reason: &'static str,
    },
    Applied {
        selected: Position,
        effects: Value,
    },
    /// The world holds the old or the new history. Only another read tells which.
    Uncertain {
        reason: &'static str,
    },
}

pub struct Request<'a> {
    pub root: &'a Path,
    pub from: u32,
    pub revision: &'a str,
    pub approval: Option<&'a str>,
}

fn position<P: Proposal>(journal: &Journal<P::World>) -> Position {
    let View {
        state,
        trace,
        native,
    } = P::view(journal);
    Position {
        boundary: journal.position().at,
        tip: journal.tip(),
        state,
        trace,
        native,
    }
}

impl<P: Proposal> Target for P {
    fn project(&self, request: Request<'_>) -> Result<Report, Failure> {
        let proposed = self.journal()?;
        let shared;
        let writer = request
            .approval
            .map(|_| Files::acquire(request.root, false))
            .transpose()?;
        let reader = match &writer {
            Some(files) => files.reader(),
            None => {
                shared = Reader::shared(request.root)?;
                &shared
            }
        };
        let stored = Journal::load(reader)?;
        let selected = position::<P>(&stored);
        let (from, at) = (u64::from(request.from), selected.boundary);
        let through = proposed.position().at;
        let refusal = if from > through {
            Some("invalid_range")
        } else if at < from {
            Some("before_start")
        } else if at > through {
            Some("past_target")
        } else if stored.start() != proposed.start() {
            Some("start_mismatch")
        } else if !stored.leads_to(&proposed) {
            Some("history_mismatch")
        } else if writer.is_some() && (at == through || at != from) {
            Some("stale_position")
        } else {
            None
        };
        let effects = match refusal {
            Some(reason) => Err(reason),
            None => P::effects(&stored, &proposed),
        };
        let effects = match effects {
            Ok(effects) => effects,
            Err(reason) => return Ok(Report::Refused { selected, reason }),
        };
        if at == through {
            return Ok(Report::Selected { selected });
        }
        if at != from {
            return Ok(Report::Partial { selected });
        }
        let target = position::<P>(&proposed);
        let root = reader.root().to_str().ok_or(Failure::Store("store_path"))?;
        let binding = serde_json::to_vec(&(
            "taktvale-project-write-2",
            root,
            P::GAME,
            request.revision,
            from,
            &selected,
            &target,
            &effects,
        ))
        .map_err(io::Error::from)?;
        let approval = format!("{:x}", Sha256::digest(binding));
        let Some(files) = writer else {
            return Ok(Report::Ready {
                selected,
                target,
                effects,
                approval,
            });
        };
        if request.approval != Some(&approval) {
            return Ok(Report::Refused {
                selected,
                reason: "approval_mismatch",
            });
        }
        let written = proposed.settle(files).and_then(|journal| {
            faults::point("project", "readback")?;
            Journal::load(journal.files().ok_or(io::ErrorKind::NotFound)?.reader())
        });
        Ok(match written {
            Ok(journal) => {
                let selected = position::<P>(&journal);
                if selected == target {
                    Report::Applied { selected, effects }
                } else {
                    Report::Uncertain {
                        reason: "readback_mismatch",
                    }
                }
            }
            Err(err) => Report::Uncertain {
                reason: storage_reason(err),
            },
        })
    }
}
