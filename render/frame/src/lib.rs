mod compile;
mod error;
mod graph;
mod ledger;
mod run;
mod schedule;

pub use compile::Plan;
pub use error::Fault;
pub use graph::{Blob, Clear, Graph, Image, Kind, PassId, TextureInfo};
pub use ledger::Ledger;
pub use run::{Done, Part, Run, Scope, Submitted};
pub use schedule::Frame;

pub type Result<T> = std::result::Result<T, Fault>;

#[cfg(test)]
mod tests;
