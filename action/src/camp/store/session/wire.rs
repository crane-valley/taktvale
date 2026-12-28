//! Version one uses a fixed request and bounded response over a single ordered stream.
use super::*;
use crate::binary::{self, Reader, Writer};
mod input;
pub const INPUT: usize = input::BYTES;
pub(super) const HEADER: usize = 56;
pub(super) const REQUEST: usize = HEADER + INPUT;
const MAGIC: &[u8; 8] = b"TVJOIN01";
const RESULTS: [Outcome; 8] = [
    Outcome::Synced,
    Outcome::Applied,
    Outcome::Duplicate,
    Outcome::Stale,
    Outcome::Conflict,
    Outcome::Forbidden,
    Outcome::Occupied,
    Outcome::OutOfOrder,
];

fn position(fields: &mut Reader<'_>) -> io::Result<Position> {
    Ok(Position {
        revision: fields.u64()?,
        tip: fields.array()?,
    })
}

fn stamp(out: &mut Writer<'_>, pos: Position) -> binary::WriteResult<()> {
    out.u64(pos.revision)?;
    out.put(&pos.tip)
}

fn version(fields: &mut Reader<'_>) -> io::Result<()> {
    if fields.take(MAGIC.len())? != MAGIC {
        return Err(invalid("Unsupported settlement session version"));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub(super) struct RequestFrame {
    pub role: Role,
    pub from: Option<Position>,
    pub input: Option<Input>,
}

impl RequestFrame {
    pub fn encode(self) -> io::Result<[u8; REQUEST]> {
        let seat = match self.role {
            Role::Observer => 0,
            Role::Builder(id @ 1..=4) => id as u8,
            Role::Builder(_) => return Err(invalid("Invalid settlement seat")),
            Role::Director => 5,
        };
        let kind = match (self.from, self.input) {
            (None, None) => 0,
            (Some(_), None) => 1,
            (Some(_), Some(value)) if value.valid() => 2,
            _ => return Err(invalid("Invalid settlement submission")),
        };
        binary::fixed(|out| {
            out.put(MAGIC)?;
            out.byte(seat)?;
            out.byte(kind)?;
            out.put(&[0; 6])?;
            if let Some(from) = self.from {
                stamp(out, from)?;
            } else {
                out.put(&[0; 40])?;
            }
            if let Some(value) = self.input {
                input::frame(value).write(out)
            } else {
                out.put(&[0; INPUT])
            }
        })
        .map_err(Into::into)
    }

    pub fn decode(b: &[u8; REQUEST]) -> io::Result<Self> {
        let mut fields = Reader::new(b);
        version(&mut fields)?;
        let role = match fields.byte()? {
            0 => Role::Observer,
            id @ 1..=4 => Role::Builder(u32::from(id)),
            5 => Role::Director,
            _ => return Err(invalid("Unknown settlement seat")),
        };
        let kind = fields.byte()?;
        fields.take(6)?;
        let base = position(&mut fields)?;
        let body = fields.take(INPUT)?;
        fields.finish()?;
        let message = Self {
            role,
            from: (kind != 0).then_some(base),
            input: if kind == 2 {
                Some(input::decode(body)?)
            } else {
                None
            },
        };
        if &message.encode()? != b {
            return Err(invalid("Invalid settlement request"));
        }
        Ok(message)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Header {
    pub position: Position,
    pub clock: Clock,
    pub players: u8,
    pub outcome: Outcome,
    pub delivery: Delivery,
    pub bytes: usize,
}
impl Header {
    fn validate(&self) -> io::Result<u32> {
        let bytes =
            u32::try_from(self.bytes).map_err(|_| invalid("Unexpected settlement payload size"))?;
        match self.delivery {
            Delivery::Current if bytes == 0 => {}
            Delivery::Snapshot if bytes > 0 && u64::from(bytes) <= Kind::Transfer.limit() => {}
            Delivery::Inputs
                if bytes > 0
                    && self.bytes.is_multiple_of(INPUT)
                    && self.bytes <= INPUT * RECENT => {}
            _ => return Err(invalid("Unexpected settlement payload size")),
        }
        match (self.clock, self.players) {
            (Clock::Live | Clock::Guided, 0) | (Clock::Race, 0..=3) => Ok(bytes),
            _ => Err(invalid("Invalid session settings")),
        }
    }

    pub fn write(self, to: &mut Vec<u8>) -> io::Result<()> {
        let bytes = self.validate()?;
        let outcome = RESULTS
            .iter()
            .position(|&k| k == self.outcome)
            .ok_or_else(|| invalid("Unknown settlement response"))?;
        let header = binary::fixed::<HEADER>(|out| {
            out.put(MAGIC)?;
            out.byte(outcome as u8)?;
            out.byte(match self.delivery {
                Delivery::Current => 0,
                Delivery::Snapshot => 1,
                Delivery::Inputs => 2,
            })?;
            out.byte(match self.clock {
                Clock::Live => 0,
                Clock::Guided => 1,
                Clock::Race => 2,
            })?;
            out.byte(self.players)?;
            out.u32(bytes)?;
            stamp(out, self.position)
        })?;
        to.clear();
        to.extend_from_slice(&header);
        Ok(())
    }

    pub fn read(b: &[u8; HEADER]) -> io::Result<Self> {
        let mut fields = Reader::new(b);
        version(&mut fields)?;
        let outcome = fields
            .lookup(&RESULTS)
            .map_err(|_| invalid("Unknown settlement response"))?;
        let delivery = match fields.byte()? {
            0 => Delivery::Current,
            1 => Delivery::Snapshot,
            2 => Delivery::Inputs,
            _ => return Err(invalid("Unexpected settlement payload size")),
        };
        let clock = match fields.byte()? {
            0 => Clock::Live,
            1 => Clock::Guided,
            2 => Clock::Race,
            _ => return Err(invalid("Invalid session settings")),
        };
        let header = Self {
            outcome,
            delivery,
            clock,
            players: fields.byte()?,
            bytes: fields.u32()? as usize,
            position: position(&mut fields)?,
        };
        fields.finish()?;
        header.validate()?;
        Ok(header)
    }
}

pub(super) fn push(to: &mut Vec<u8>, value: Input) -> io::Result<()> {
    to.extend_from_slice(&input::frame(value).encode()?);
    Ok(())
}

/// Use the same canonical body for a cooked operation and a live input.
pub fn encode_input(value: Input) -> io::Result<[u8; INPUT]> {
    if !value.valid() {
        return Err(invalid("Invalid settlement operation"));
    }
    Ok(input::frame(value).encode()?)
}

/// Decode exactly one canonical settlement body, including all reserved bytes.
pub fn operation(b: &[u8]) -> io::Result<Input> {
    input::decode(b)
}
