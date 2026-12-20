//! Bounded stream framing for the local host experiment. A trusted adapter
//! pairs each stream with one seat before this protocol starts.
use crate::{
    Action, Command, Event, Id,
    session::{Delivery, Operation},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};

pub const REQUEST_BYTES: usize = 256;
pub const RESPONSE_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub protocol: u16,
    pub rules: u16,
    pub content: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Join {
        version: Version,
    },
    Input {
        session: u32,
        sequence: u32,
        target: u32,
        action: Action,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
pub enum Response {
    Refused,
    Joined {
        actor: Id,
        session: u32,
        boundary: u32,
        state: Vec<u8>,
    },
    Stale {
        sequence: u32,
    },
    Committed {
        session: u32,
        sequence: u32,
        boundary: u32,
        state: Vec<u8>,
        accepted: Vec<Command>,
        events: Vec<Event>,
    },
}

pub struct Binding {
    actor: Id,
    connection: u32,
    joined: bool,
}

impl Binding {
    pub fn new(actor: Id, connection: u32) -> Self {
        Self {
            actor,
            connection,
            joined: false,
        }
    }

    pub fn actor(&self) -> Id {
        self.actor
    }
    /// Each stream gets exactly one successful handshake.
    pub fn join(&mut self, expected: Version, request: Request) -> bool {
        if self.joined || !matches!(request,Request::Join{version} if version==expected) {
            return false;
        }
        self.joined = true;
        true
    }

    pub fn input(&self, request: Request) -> io::Result<(u32, Delivery)> {
        if self.joined
            && let Request::Input {
                session,
                sequence,
                target,
                action,
            } = request
        {
            return Ok((
                sequence,
                Delivery {
                    session,
                    actor: self.actor,
                    connection: self.connection,
                    operation: Operation::Input { target, action },
                },
            ));
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Expected a joined input",
        ))
    }
}

fn write_frame(out: &mut impl Write, body: &impl Serialize, limit: usize) -> io::Result<()> {
    let bytes = serde_json::to_vec(body)?;
    if bytes.len() + 2 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Frame too large",
        ));
    }
    out.write_all(&(bytes.len() as u16).to_le_bytes())?;
    out.write_all(&bytes)?;
    out.flush()
}

fn read_frame<T: DeserializeOwned>(input: &mut impl Read, limit: usize) -> io::Result<T> {
    let mut header = [0; 2];
    input.read_exact(&mut header)?;
    let size = usize::from(u16::from_le_bytes(header));
    if size == 0 || size + 2 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid frame length",
        ));
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

impl Request {
    pub fn send(&self, out: &mut impl Write) -> io::Result<()> {
        write_frame(out, self, REQUEST_BYTES)
    }
    pub fn receive(input: &mut impl Read) -> io::Result<Self> {
        read_frame(input, REQUEST_BYTES)
    }
}
impl Response {
    pub fn send(&self, out: &mut impl Write) -> io::Result<()> {
        write_frame(out, self, RESPONSE_BYTES)
    }
    pub fn receive(input: &mut impl Read) -> io::Result<Self> {
        read_frame(input, RESPONSE_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const VERSION: Version = Version {
        protocol: 1,
        rules: 1,
        content: 2,
    };
    fn command() -> Request {
        Request::Input {
            session: 9,
            sequence: 4,
            target: 10,
            action: Action::Right,
        }
    }

    #[test]
    fn versioned_join_and_seat_binding() {
        let mut link = Binding::new(Id(2, 7), 42);
        assert!(link.input(command()).is_err());
        for version in [
            Version {
                protocol: 2,
                ..VERSION
            },
            Version {
                rules: 2,
                ..VERSION
            },
            Version {
                content: 1,
                ..VERSION
            },
        ] {
            assert!(!link.join(VERSION, Request::Join { version }));
            assert!(link.input(command()).is_err());
        }
        let join = Request::Join { version: VERSION };
        assert!(link.join(VERSION, join));
        assert!(!link.join(VERSION, join));
        assert!(link.input(join).is_err());
        let (seq, delivery) = link.input(command()).unwrap();
        assert_eq!(
            (seq, delivery.actor, delivery.connection, delivery.session),
            (4, Id(2, 7), 42, 9)
        );
    }

    #[test]
    fn partial_oversize_and_forged_frames_fail() {
        let mut ok = Vec::new();
        command().send(&mut ok).unwrap();
        for n in 0..ok.len() {
            assert!(Request::receive(&mut &ok[..n]).is_err());
        }
        for n in [0u16, 255, 65535] {
            let mut bytes = n.to_le_bytes().to_vec();
            bytes.extend([42; 4]);
            let mut input = bytes.as_slice();
            assert_eq!(
                Request::receive(&mut input).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(input, &[42; 4]);
        }
        let mut bytes = Vec::new();
        write_frame(&mut bytes,&serde_json::json!({"kind":"input","session":9,"actor":[1,1],"sequence":4,"target":10,"action":"right"}),REQUEST_BYTES).unwrap();
        assert!(Request::receive(&mut bytes.as_slice()).is_err());
        command().send(&mut ok).unwrap();
        let mut input = ok.as_slice();
        for _ in 0..2 {
            assert!(matches!(
                Request::receive(&mut input),
                Ok(Request::Input { sequence: 4, .. })
            ));
        }
        assert!(input.is_empty());
    }
}
