//! What a host of any Taktvale game shares. No module here knows the rules of a game.
pub mod admission;
pub mod binary;
pub mod project;
pub mod publication;
pub mod replication;
pub mod schema;
pub mod socket;

pub fn invalid(reason: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, reason)
}
