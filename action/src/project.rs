//! Admission and recovery for existing local project stores. Native writers own publication.
use crate::publication::{Files, Reader};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{io, path::Path};

#[cfg(test)]
mod tests;

/// The complete input prefix ending at the requested boundary.
pub trait Target {
    fn project(&self, request: Request<'_>) -> Result<Report, Failure>;
}

/// Admission failures precede publication. A failure during publication returns Uncertain.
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
    pub phase: &'static str,
    pub ordinal: u64,
    pub tip: String,
    pub state: String,
    pub trace: Option<String>,
    pub native: Value,
}

/// Fallback repairs describe this read, independently of the logical position.
#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Selection {
    pub selected: Position,
    pub pending_repairs: Vec<String>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Report {
    Ready {
        #[serde(flatten)]
        store: Selection,
        target: Position,
        effects: Value,
        approval: String,
    },
    Selected(Selection),
    Partial(Selection),
    Refused {
        #[serde(flatten)]
        store: Selection,
        reason: &'static str,
    },
    Applied {
        #[serde(flatten)]
        store: Selection,
        effects: Value,
    },
    /// Nothing after the last successful call is safe to announce until a fresh read.
    Uncertain {
        attempt: Attempt,
        reason: &'static str,
    },
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteStage {
    Publish,
    Readback,
}

/// Completed native calls give a lower bound on progress, never a substitute for reopening.
#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Attempt {
    pub stage: WriteStage,
    pub completed_through: u64,
    pub completed_ordinal: u64,
    pub attempting_through: u64,
}

pub(crate) struct Prepared<F> {
    pub current: Selection,
    pub target: Position,
    pub problem: Option<&'static str>,
    pub effects: Value,
    pub publish: F,
}

/// A grant is local to the directory, resolved source, selected prefix and proposed write.
/// Omit it for a non-mutating comparison.
pub struct Request<'a> {
    pub root: &'a Path,
    pub from: u32,
    pub revision: &'a str,
    pub approval: Option<&'a str>,
}

impl Request<'_> {
    pub(crate) fn run<F>(
        self,
        game: &str,
        prepare: impl FnOnce(&Reader) -> Result<Prepared<F>, Failure>,
    ) -> Result<Report, Failure>
    where
        F: FnOnce(Files, &mut Attempt) -> io::Result<Selection>,
    {
        let shared;
        let writer = self
            .approval
            .map(|_| Files::acquire(self.root, false))
            .transpose()?;
        let reader = match &writer {
            Some(files) => files.reader(),
            None => {
                shared = Reader::shared(self.root)?;
                &shared
            }
        };
        let Prepared {
            current: store,
            target,
            problem,
            effects,
            publish,
        } = prepare(reader)?;
        let at = store.selected.boundary;
        let through = target.boundary;
        let from = u64::from(self.from);
        let reason = if from > through {
            Some("invalid_range")
        } else if at < from {
            Some("before_start")
        } else if at > through {
            Some("past_target")
        } else {
            problem
        };
        if let Some(reason) = reason {
            return Ok(Report::Refused { store, reason });
        }
        if at == through || at != from {
            return Ok(if writer.is_some() {
                Report::Refused {
                    store,
                    reason: "stale_position",
                }
            } else if store.selected == target {
                Report::Selected(store)
            } else {
                Report::Partial(store)
            });
        }
        let root = reader.root().to_str().ok_or(Failure::Store("store_path"))?;
        let binding = serde_json::to_vec(&(
            "taktvale-project-write-1",
            root,
            game,
            self.revision,
            self.from,
            &store,
            &target,
            &effects,
        ))
        .map_err(io::Error::from)?;
        let approval = format!("{:x}", Sha256::digest(binding));
        let Some(files) = writer else {
            return Ok(Report::Ready {
                store,
                target,
                effects,
                approval,
            });
        };
        if self.approval != Some(&approval) {
            return Ok(Report::Refused {
                store,
                reason: "approval_mismatch",
            });
        }
        let mut attempt = Attempt {
            stage: WriteStage::Publish,
            completed_through: at,
            completed_ordinal: store.selected.ordinal,
            attempting_through: through,
        };
        Ok(match publish(files, &mut attempt) {
            Ok(view) if !view.pending_repairs.is_empty() => Report::Uncertain {
                attempt,
                reason: "readback_needs_repair",
            },
            Ok(store) if store.selected == target => Report::Applied { store, effects },
            Ok(_) => Report::Uncertain {
                attempt,
                reason: "readback_mismatch",
            },
            Err(err) => Report::Uncertain {
                attempt,
                reason: storage_reason(err),
            },
        })
    }
}
