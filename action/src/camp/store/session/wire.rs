//! Version one uses a fixed request and bounded response over a single ordered stream.
use super::*;
mod input;
pub(super) const INPUT: usize = input::BYTES;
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

fn position(b: &[u8]) -> Position {
    Position {
        revision: u64::from_le_bytes(b[16..24].try_into().unwrap()),
        tip: b[24..56].try_into().unwrap(),
    }
}
fn stamp(b: &mut [u8], pos: Position) {
    b[16..24].copy_from_slice(&pos.revision.to_le_bytes());
    b[24..56].copy_from_slice(&pos.tip);
}
fn version(b: &[u8]) -> io::Result<()> {
    if !b.starts_with(MAGIC) {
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
        let mut data = [0; REQUEST];
        data[..8].copy_from_slice(MAGIC);
        data[8] = match self.role {
            Role::Observer => 0,
            Role::Builder(id @ 1..=4) => id as u8,
            Role::Builder(_) => return Err(invalid("Invalid settlement seat")),
            Role::Director => 5,
        };
        if let Some(from) = self.from {
            data[9] = 1;
            stamp(&mut data, from);
        }
        if let Some(input) = self.input {
            if self.from.is_none() || !input.valid() {
                return Err(invalid("Invalid settlement submission"));
            }
            data[9] = 2;
            data[HEADER..].copy_from_slice(&input::encode(input));
        }
        Ok(data)
    }
    pub fn decode(b: &[u8; REQUEST]) -> io::Result<Self> {
        version(b)?;
        let role = match b[8] {
            0 => Role::Observer,
            1..=4 => Role::Builder(u32::from(b[8])),
            5 => Role::Director,
            _ => return Err(invalid("Unknown settlement seat")),
        };
        let message = Self {
            role,
            from: (b[9] != 0).then(|| position(b)),
            input: if b[9] == 2 {
                Some(input::decode(&b[HEADER..])?)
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
    pub fn write(self, to: &mut Vec<u8>) {
        to.clear();
        to.resize(HEADER, 0);
        to[..8].copy_from_slice(MAGIC);
        to[8] = RESULTS.iter().position(|&k| k == self.outcome).unwrap() as u8;
        to[9] = match self.delivery {
            Delivery::Current => 0,
            Delivery::Snapshot => 1,
            Delivery::Inputs => 2,
        };
        to[10] = match self.clock {
            Clock::Live => 0,
            Clock::Guided => 1,
            Clock::Race => 2,
        };
        to[11] = self.players;
        to[12..16].copy_from_slice(&(self.bytes as u32).to_le_bytes());
        stamp(to, self.position);
    }
    pub fn read(b: &[u8; HEADER]) -> io::Result<Self> {
        version(b)?;
        let bytes = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let delivery = match b[9] {
            0 if bytes == 0 => Delivery::Current,
            1 if bytes > 0 && bytes as u64 <= Kind::Transfer.limit() => Delivery::Snapshot,
            2 if bytes > 0 && bytes.is_multiple_of(INPUT) && bytes <= INPUT * RECENT => {
                Delivery::Inputs
            }
            _ => return Err(invalid("Unexpected settlement payload size")),
        };
        let Some(&outcome) = RESULTS.get(b[8] as usize) else {
            return Err(invalid("Unknown settlement response"));
        };
        let clock = match (b[10], b[11]) {
            (0, 0) => Clock::Live,
            (1, 0) => Clock::Guided,
            (2, 0..=3) => Clock::Race,
            _ => return Err(invalid("Invalid session settings")),
        };
        Ok(Self {
            position: position(b),
            clock,
            players: b[11],
            outcome,
            delivery,
            bytes,
        })
    }
}
pub(super) fn push(to: &mut Vec<u8>, value: Input) {
    to.extend_from_slice(&input::encode(value))
}
pub(super) fn operation(b: &[u8]) -> io::Result<Input> {
    input::decode(b)
}
