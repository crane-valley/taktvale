//! Read-only settlement product. No store, live host or other project adapter.
pub mod camp;
mod check;
#[path = "mcp/message.rs"]
mod message;
pub mod protocol;
#[path = "scenario/project/replay.rs"]
mod replay;
#[path = "scenario/project/settlement.rs"]
mod settlement;

fn main() -> std::process::ExitCode {
    check::main::<settlement::Settlement>()
}
