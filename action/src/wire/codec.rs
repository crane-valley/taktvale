use super::{REQUEST_BYTES, RESPONSE_BYTES, Request, Response, Version};
use crate::binary::{Reader, Writer};
use crate::{Action, Arena, Command, Event, Hit, Id, SAVE_BYTES, SLOTS};
use std::io::{self, Read, Write};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid session message")
}

#[inline]
fn packet(
    storage: &mut [u8],
    limit: usize,
    fill: impl FnOnce(&mut Writer<'_>) -> io::Result<()>,
) -> io::Result<&[u8]> {
    let (prefix, payload) = storage
        .split_first_chunk_mut::<2>()
        .ok_or(io::ErrorKind::WriteZero)?;
    let mut writer = Writer::new(payload);
    fill(&mut writer)?;
    let size = writer.len();
    if size == 0 || size + 2 > limit {
        return Err(invalid());
    }
    let length = u16::try_from(size).map_err(|_| invalid())?;
    *prefix = length.to_le_bytes();
    Ok(&storage[..size + 2])
}

fn body(frame: &[u8], limit: usize) -> io::Result<&[u8]> {
    let mut fields = Reader::new(frame);
    let size = usize::from(fields.u16()?);
    if size == 0 || frame.len() > limit {
        return Err(invalid());
    }
    let contents = fields.take(size)?;
    fields.finish()?;
    Ok(contents)
}

fn read_frame<'a>(input: &mut impl Read, storage: &'a mut [u8]) -> io::Result<&'a [u8]> {
    let mut header = [0; 2];
    input.read_exact(&mut header)?;
    let size = usize::from(u16::from_le_bytes(header));
    if size == 0 || size + 2 > storage.len() {
        return Err(invalid());
    }
    let payload = &mut storage[..size];
    input.read_exact(payload)?;
    Ok(payload)
}

const ACTIONS: [Action; 6] = [
    Action::Left,
    Action::Right,
    Action::Up,
    Action::Down,
    Action::Attack,
    Action::Dodge,
];
#[inline]
fn action_code(action: Action) -> io::Result<u8> {
    ACTIONS
        .iter()
        .position(|&a| a == action)
        .map(|i| i as u8)
        .ok_or_else(invalid)
}

#[inline]
fn put_id(out: &mut Writer<'_>, id: Id) -> io::Result<()> {
    if usize::from(id.0) >= SLOTS || id.1 == 0 {
        return Err(invalid());
    }
    out.byte(id.0)?;
    out.u16(id.1).map_err(Into::into)
}

fn id(fields: &mut Reader<'_>) -> io::Result<Id> {
    let id = Id(fields.byte()?, fields.u16()?);
    if usize::from(id.0) >= SLOTS || id.1 == 0 {
        return Err(invalid());
    }
    Ok(id)
}

fn action(fields: &mut Reader<'_>) -> io::Result<Action> {
    fields.lookup(&ACTIONS).map_err(|_| invalid())
}

fn snapshot(fields: &mut Reader<'_>, boundary: u32) -> io::Result<[u8; SAVE_BYTES]> {
    let bytes = fields.array()?;
    if Arena::load(&bytes).map_err(|_| invalid())?.tick() != boundary {
        return Err(invalid());
    }
    Ok(bytes)
}

impl Request {
    /// Largest complete frame produced by this protocol version.
    pub const MAX_ENCODED: usize = 2 + 1 + 3 * 4 + 1;

    pub fn send(&self, out: &mut impl Write) -> io::Result<()> {
        let mut storage = [0; Self::MAX_ENCODED];
        out.write_all(self.encode_into(&mut storage)?)?;
        out.flush()
    }

    /// Encode into caller-owned memory. Only the returned prefix may be sent.
    #[inline]
    pub fn encode_into<'a>(&self, storage: &'a mut [u8]) -> io::Result<&'a [u8]> {
        packet(storage, REQUEST_BYTES, |b| {
            match *self {
                Self::Join { version } => {
                    b.byte(1)?;
                    b.u16(version.protocol)?;
                    b.u16(version.rules)?;
                    b.u32(version.content)?;
                }
                Self::Input {
                    session,
                    sequence,
                    target,
                    action,
                } => {
                    b.byte(2)?;
                    for x in [session, sequence, target] {
                        b.u32(x)?;
                    }
                    b.byte(action_code(action)?)?;
                }
            }
            Ok(())
        })
    }
    pub fn receive(input: &mut impl Read) -> io::Result<Self> {
        let mut buf = [0; REQUEST_BYTES];
        Self::parse(read_frame(input, &mut buf)?)
    }

    /// Decode exactly one length-prefixed message, rejecting trailing bytes.
    pub fn decode(frame: &[u8]) -> io::Result<Self> {
        Self::parse(body(frame, REQUEST_BYTES)?)
    }

    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let mut f = Reader::new(bytes);
        let request = match f.byte()? {
            1 => Self::Join {
                version: Version {
                    protocol: f.u16()?,
                    rules: f.u16()?,
                    content: f.u32()?,
                },
            },
            2 => Self::Input {
                session: f.u32()?,
                sequence: f.u32()?,
                target: f.u32()?,
                action: action(&mut f)?,
            },
            _ => return Err(invalid()),
        };
        f.finish()?;
        Ok(request)
    }
}

impl Response {
    /// Largest complete frame produced by this protocol version.
    pub const MAX_ENCODED: usize = 2 + 1 + 3 * 4 + SAVE_BYTES + 2 + SLOTS * 4 + SLOTS * SLOTS * 12;

    pub fn send(&self, out: &mut impl Write) -> io::Result<()> {
        let mut storage = [0; Self::MAX_ENCODED];
        out.write_all(self.encode_into(&mut storage)?)?;
        out.flush()
    }

    /// Encode into caller-owned memory. Only the returned prefix may be sent.
    #[inline]
    pub fn encode_into<'a>(&self, storage: &'a mut [u8]) -> io::Result<&'a [u8]> {
        packet(storage, RESPONSE_BYTES, |b| {
            match self {
                Self::Refused => b.byte(3)?,
                Self::Stale { sequence } => {
                    b.byte(4)?;
                    b.u32(*sequence)?;
                }
                Self::Joined {
                    actor,
                    session,
                    boundary,
                    state,
                } => {
                    b.byte(5)?;
                    put_id(b, *actor)?;
                    b.u32(*session)?;
                    b.u32(*boundary)?;
                    b.put(state)?;
                }
                Self::Committed {
                    session,
                    sequence,
                    boundary,
                    state,
                    accepted,
                    events,
                } => {
                    if accepted.len() > SLOTS || events.len() > SLOTS * SLOTS {
                        return Err(invalid());
                    }
                    b.byte(6)?;
                    for x in [session, sequence, boundary] {
                        b.u32(*x)?;
                    }
                    b.put(state)?;
                    b.byte(accepted.len() as u8)?;
                    for cmd in accepted {
                        put_id(b, cmd.actor)?;
                        b.byte(action_code(cmd.action)?)?;
                    }
                    b.byte(events.len() as u8)?;
                    for event in events {
                        match event {
                            Event::Death(id) => {
                                b.byte(0)?;
                                put_id(b, *id)?;
                            }
                            Event::Hit(h) => {
                                b.byte(1)?;
                                put_id(b, h.target)?;
                                put_id(b, h.attacker)?;
                                b.u32(h.start)?;
                                b.byte(h.window)?;
                            }
                        }
                    }
                }
            }
            Ok(())
        })
    }

    pub fn receive(input: &mut impl Read) -> io::Result<Self> {
        let mut buf = [0; RESPONSE_BYTES];
        Self::parse(read_frame(input, &mut buf)?)
    }

    /// Decode exactly one length-prefixed message, rejecting trailing bytes.
    pub fn decode(frame: &[u8]) -> io::Result<Self> {
        Self::parse(body(frame, RESPONSE_BYTES)?)
    }

    fn parse(bytes: &[u8]) -> io::Result<Self> {
        let mut f = Reader::new(bytes);
        let response = match f.byte()? {
            3 => Self::Refused,
            4 => Self::Stale { sequence: f.u32()? },
            5 => {
                let actor = id(&mut f)?;
                let session = f.u32()?;
                let boundary = f.u32()?;
                let state = snapshot(&mut f, boundary)?;
                Self::Joined {
                    actor,
                    session,
                    boundary,
                    state,
                }
            }
            6 => {
                let session = f.u32()?;
                let sequence = f.u32()?;
                let boundary = f.u32()?;
                let state = snapshot(&mut f, boundary)?;
                let commands = f.count(SLOTS, 4)?;
                let mut accepted = Vec::with_capacity(commands);
                for _ in 0..commands {
                    let actor = id(&mut f)?;
                    if accepted
                        .last()
                        .is_some_and(|c: &Command| c.actor.0 >= actor.0)
                    {
                        return Err(invalid());
                    }
                    accepted.push(Command {
                        actor,
                        action: action(&mut f)?,
                    });
                }
                let count = f.count(SLOTS * SLOTS, 4)?;
                let mut events = Vec::with_capacity(count);
                for _ in 0..count {
                    events.push(match f.byte()? {
                        0 => Event::Death(id(&mut f)?),
                        1 => {
                            let hit = Hit {
                                target: id(&mut f)?,
                                attacker: id(&mut f)?,
                                start: f.u32()?,
                                window: f.byte()?,
                            };
                            if hit.window > 1
                                || hit.start >= boundary
                                || hit.target.0 == hit.attacker.0
                            {
                                return Err(invalid());
                            }
                            Event::Hit(hit)
                        }
                        _ => return Err(invalid()),
                    });
                }
                Self::Committed {
                    session,
                    sequence,
                    boundary,
                    state,
                    accepted,
                    events,
                }
            }
            _ => return Err(invalid()),
        };
        f.finish()?;
        Ok(response)
    }
}
