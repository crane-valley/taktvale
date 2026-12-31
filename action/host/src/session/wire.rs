use crate::{
    binary::{self, Bounds, Reader},
    invalid,
    journal::{Hash, MAX_START, Position, position},
};
use std::{fmt, io};

/// Raise this number with every change of the bytes or the meaning of a room
/// greeting, a session frame, a game's body, outcome or settings, or an observation.
pub const PROTOCOL: u32 = 1;
pub const MAX_BODY: usize = 32;
pub const MAX_COMMIT: usize = 64 * 1024;
pub const GREETING: usize = 32 + 2 + 40;

const LAST: u8 = 1;
const STAMPED: u8 = 2;

pub struct Greeting {
    pub identity: Hash,
    pub seat: u8,
    pub known: Option<Position>,
}

impl Greeting {
    pub fn encode(&self) -> io::Result<[u8; GREETING]> {
        let known = self.known.unwrap_or(Position {
            at: 0,
            tip: [0; 32],
        });
        Ok(binary::fixed(|out| {
            out.put(&self.identity)?;
            out.byte(self.seat)?;
            out.byte(self.known.is_some().into())?;
            out.u64(known.at)?;
            out.put(&known.tip)
        })?)
    }

    pub fn decode(bytes: &[u8; GREETING]) -> io::Result<Self> {
        let mut fields = Reader::new(bytes);
        let greeting = Self {
            identity: fields.array()?,
            seat: fields.byte()?,
            known: match fields.byte()? {
                0 => None,
                1 => Some(position(&mut fields)?),
                _ => return Err(invalid("Invalid session greeting")),
            },
        };
        if greeting.known.is_none() && bytes[GREETING - 40..] != [0; 40] {
            return Err(invalid("Position of an unknown history"));
        }
        Ok(greeting)
    }
}

/// Why a host did not let a guest in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Build,
    Seat,
    Taken,
    History,
    Full,
    Ended,
}

const REFUSALS: [Refusal; 6] = [
    Refusal::Build,
    Refusal::Seat,
    Refusal::Taken,
    Refusal::History,
    Refusal::Full,
    Refusal::Ended,
];

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Build => "The host runs another version of this game",
            Self::Seat => "This seat is not offered",
            Self::Taken => "This seat is already taken",
            Self::History => "The host has another history of this world",
            Self::Full => "The host has no room for another watcher",
            Self::Ended => "The session has ended",
        })
    }
}

impl std::error::Error for Refusal {}

impl From<Refusal> for io::Error {
    fn from(refusal: Refusal) -> Self {
        let kind = match refusal {
            Refusal::Taken => io::ErrorKind::AddrInUse,
            _ => io::ErrorKind::ConnectionRefused,
        };
        Self::new(kind, refusal)
    }
}

impl Refusal {
    /// The reason in an error of [`Guest::join`](super::Guest::join).
    pub fn of(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref().copied()
    }
}

pub enum Message<'a> {
    Submit { at: u64, body: &'a [u8] },
    Sync,
    Ready,
    Ping,
    Receipt(Hash),
}

pub enum Frame<'a> {
    Refused(Refusal),
    Welcome(u8),
    Start(&'a [u8]),
    Commit(Commit<'a>),
    Answer { number: u32, outcome: u8 },
}

pub struct Commit<'a> {
    pub last: bool,
    pub seats: u8,
    pub events: &'a [u8],
    pub stamp: Option<Hash>,
}

enum Stop {
    Short,
    Wrong,
}

impl From<Bounds> for Stop {
    fn from(_: Bounds) -> Self {
        Self::Short
    }
}

fn first<'a, T>(
    bytes: &'a [u8],
    parse: impl FnOnce(&mut Reader<'a>) -> Result<T, Stop>,
) -> io::Result<Option<(T, usize)>> {
    let mut fields = Reader::new(bytes);
    match parse(&mut fields) {
        Ok(message) => Ok(Some((message, bytes.len() - fields.left()))),
        Err(Stop::Short) => Ok(None),
        Err(Stop::Wrong) => Err(invalid("Invalid session frame")),
    }
}

fn block<'a>(fields: &mut Reader<'a>, limit: usize) -> Result<&'a [u8], Stop> {
    let length = fields.u32()? as usize;
    if length > limit {
        return Err(Stop::Wrong);
    }
    Ok(fields.take(length)?)
}

impl<'a> Message<'a> {
    pub fn read(bytes: &'a [u8]) -> io::Result<Option<(Self, usize)>> {
        first(bytes, |fields| {
            Ok(match fields.byte()? {
                1 => {
                    let at = fields.u64()?;
                    let length = fields.byte()?.into();
                    if !(1..=MAX_BODY).contains(&length) {
                        return Err(Stop::Wrong);
                    }
                    Self::Submit {
                        at,
                        body: fields.take(length)?,
                    }
                }
                2 => Self::Sync,
                3 => Self::Ready,
                4 => Self::Ping,
                5 => Self::Receipt(fields.array()?),
                _ => return Err(Stop::Wrong),
            })
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Submit { at, body } => {
                out.push(1);
                out.extend(at.to_le_bytes());
                out.push(body.len() as u8);
                out.extend(*body);
            }
            Self::Sync => out.push(2),
            Self::Ready => out.push(3),
            Self::Ping => out.push(4),
            Self::Receipt(stamp) => {
                out.push(5);
                out.extend(stamp);
            }
        }
    }
}

impl<'a> Frame<'a> {
    pub fn read(bytes: &'a [u8]) -> io::Result<Option<(Self, usize)>> {
        first(bytes, |fields| {
            Ok(match fields.byte()? {
                0 => {
                    let reason = usize::from(fields.byte()?);
                    Self::Refused(*REFUSALS.get(reason).ok_or(Stop::Wrong)?)
                }
                1 => Self::Welcome(fields.byte()?),
                2 => Self::Start(block(fields, MAX_START)?),
                3 => {
                    let flags = fields.byte()?;
                    let seats = fields.byte()?;
                    let events = block(fields, MAX_COMMIT)?;
                    if flags > LAST | STAMPED || flags == LAST || seats > 0x1f {
                        return Err(Stop::Wrong);
                    }
                    Self::Commit(Commit {
                        last: flags & LAST != 0,
                        seats,
                        events,
                        stamp: match flags & STAMPED {
                            0 => None,
                            _ => Some(fields.array()?),
                        },
                    })
                }
                4 => Self::Answer {
                    number: fields.u32()?,
                    outcome: fields.byte()?,
                },
                _ => return Err(Stop::Wrong),
            })
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Refused(reason) => {
                let code = REFUSALS.iter().position(|r| r == reason);
                out.extend([0, code.unwrap_or_default() as u8]);
            }
            Self::Welcome(settings) => out.extend([1, *settings]),
            Self::Start(start) => {
                out.push(2);
                out.extend((start.len() as u32).to_le_bytes());
                out.extend(*start);
            }
            Self::Commit(commit) => {
                let last = if commit.last { LAST } else { 0 };
                let stamped = if commit.stamp.is_some() { STAMPED } else { 0 };
                out.extend([3, last | stamped, commit.seats]);
                out.extend((commit.events.len() as u32).to_le_bytes());
                out.extend(commit.events);
                out.extend(commit.stamp.iter().flatten());
            }
            Self::Answer { number, outcome } => {
                out.push(4);
                out.extend(number.to_le_bytes());
                out.push(*outcome);
            }
        }
    }
}
