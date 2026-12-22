//! Local, fixed-seat play. Display state is never used to pace network turns.
use anyhow::{Result, ensure};

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
pub mod worker;

#[derive(Debug, PartialEq, Eq)]
pub enum Endpoint {
    Host { port: u16, guests: Vec<u8> },
    Join { port: u16, seat: u8 },
}
impl Endpoint {
    pub fn parse(op: &str, port: &str, seats: &str) -> Result<Self> {
        let port: u16 = port.parse()?;
        if op == "join" {
            let seat: u8 = seats.parse()?;
            ensure!(
                port != 0 && (1..=4).contains(&seat),
                "Join a nonzero port with seat 1 to 4"
            );
            return Ok(Self::Join { port, seat });
        }
        let mut guests = Vec::new();
        for value in seats.split(',') {
            let s: u8 = value.parse()?;
            ensure!(
                (2..=4).contains(&s) && !guests.contains(&s),
                "Invite unique seats 2 to 4"
            );
            guests.push(s);
        }
        Ok(Self::Host { port, guests })
    }
    pub fn seat(&self) -> u8 {
        match self {
            Self::Host { .. } => 1,
            Self::Join { seat, .. } => *seat,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Room {
    pub endpoint: Endpoint,
    pub stop: Option<u32>,
    pub guide: bool,
    pub background_fps: Option<u16>,
}
