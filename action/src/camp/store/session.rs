//! Ordered settlement replication for a trusted loopback party.
//! Clients follow the committed host. A seat belongs to a connection.
use super::{Event, Hash, Image, Kind, Store, change_bytes, codec, invalid};
use crate::camp::{Camp, Id, Input, Key, Mode, Plan, Reply, Request, Task};
use serde::Serialize;
use std::{
    io,
    net::{SocketAddr, SocketAddrV4, TcpStream},
    time::Duration,
};

mod client;
mod guide;
mod host;
mod race;
mod replica;
mod socket;
#[cfg(test)]
mod tests;
mod wire;

pub use client::Client;
pub use guide::{Guide, Walkthrough};
pub use race::Race;
pub use replica::Replica;
pub use socket::Server;
pub use wire::{INPUT as INPUT_BYTES, encode_input, operation as decode_input};

const RECENT: usize = 96;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Position {
    revision: u64,
    tip: Hash,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Observer,
    Builder(Id),
    Director,
}

impl Role {
    pub fn parse(text: &str) -> io::Result<Self> {
        match text {
            "watch" => Ok(Self::Observer),
            "director" => Ok(Self::Director),
            "1" | "2" | "3" | "4" => Ok(Self::Builder(u32::from(text.as_bytes()[0] - b'0'))),
            _ => Err(invalid("Choose a builder from 1 to 4, watch or director")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Live,
    Guided,
    Race,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Synced,
    Applied,
    Duplicate,
    Stale,
    Conflict,
    Forbidden,
    Occupied,
    OutOfOrder,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Current,
    Snapshot,
    Inputs,
}

#[derive(Debug, Serialize)]
pub struct Update {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub race: Option<Race>,
    pub outcome: Outcome,
    pub delivery: Delivery,
    pub payload_bytes: usize,
    /// Includes the other players' inputs committed since the previous update.
    pub inputs: Vec<(Input, Reply)>,
}

pub fn endpoint(text: &str) -> io::Result<SocketAddrV4> {
    let addr: SocketAddrV4 = text
        .parse()
        .map_err(|_| invalid("Expected 127.0.0.1:PORT"))?;
    check_address(addr)?;
    Ok(addr)
}
fn check_address(addr: SocketAddrV4) -> io::Result<()> {
    if !addr.ip().is_loopback() {
        return Err(invalid("Use a loopback address"));
    }
    Ok(())
}
