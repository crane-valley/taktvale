//! Read-only expedition product. No store, live host or other project adapter.
mod check;
#[path = "scenario/project/expedition.rs"]
mod expedition;
pub mod frontier;
pub mod hunt;
#[path = "mcp/message.rs"]
mod message;
mod protocol;
#[path = "scenario/project/replay.rs"]
mod replay;
pub mod space3;
pub mod wilds;

fn main() -> std::process::ExitCode {
    check::main::<expedition::Expedition>()
}
