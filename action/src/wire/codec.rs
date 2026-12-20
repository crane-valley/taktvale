use super::{REQUEST_BYTES, RESPONSE_BYTES, Request, Response, Version};
use crate::{Action, Arena, Command, Event, Hit, Id, SAVE_BYTES, SLOTS};
use std::io::{self, Read, Write};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid session message")
}

fn write_frame(out: &mut impl Write, body: &[u8], limit: usize) -> io::Result<()> {
    if body.len() + 2 > limit {
        return Err(invalid());
    }
    out.write_all(&(body.len() as u16).to_le_bytes())?;
    out.write_all(body)?;
    out.flush()
}

fn read_frame(input: &mut impl Read, storage: &mut [u8]) -> io::Result<usize> {
    let mut header = [0; 2];
    input.read_exact(&mut header)?;
    let size = usize::from(u16::from_le_bytes(header));
    if size == 0 || size + 2 > storage.len() {
        return Err(invalid());
    }
    input.read_exact(&mut storage[..size])?;
    Ok(size)
}

const ACTIONS: [Action; 6] = [
    Action::Left,
    Action::Right,
    Action::Up,
    Action::Down,
    Action::Attack,
    Action::Dodge,
];
fn action_code(action: Action) -> io::Result<u8> {
    ACTIONS
        .iter()
        .position(|&a| a == action)
        .map(|i| i as u8)
        .ok_or_else(invalid)
}

fn put_id(out: &mut Vec<u8>, id: Id) -> io::Result<()> {
    if usize::from(id.0) >= SLOTS || id.1 == 0 {
        return Err(invalid());
    }
    out.push(id.0);
    out.extend(id.1.to_le_bytes());
    Ok(())
}

struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk::<N>().ok_or_else(invalid)?;
        self.0 = rest;
        Ok(*bytes)
    }
    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn word(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn id(&mut self) -> io::Result<Id> {
        let id = Id(self.byte()?, u16::from_le_bytes(self.take()?));
        if usize::from(id.0) >= SLOTS || id.1 == 0 {
            return Err(invalid());
        }
        Ok(id)
    }
    fn action(&mut self) -> io::Result<Action> {
        ACTIONS
            .get(usize::from(self.byte()?))
            .copied()
            .ok_or_else(invalid)
    }
    fn count(&mut self, max: usize) -> io::Result<usize> {
        let n = usize::from(self.byte()?);
        if n > max {
            return Err(invalid());
        }
        Ok(n)
    }
    fn snapshot(&mut self, boundary: u32) -> io::Result<[u8; SAVE_BYTES]> {
        let bytes = self.take()?;
        if Arena::load(&bytes).map_err(|_| invalid())?.tick() != boundary {
            return Err(invalid());
        }
        Ok(bytes)
    }
    fn finish(self) -> io::Result<()> {
        if !self.0.is_empty() {
            return Err(invalid());
        }
        Ok(())
    }
}

impl Request {
    pub fn send(&self, out: &mut impl Write) -> io::Result<()> {
        let mut b = Vec::new();
        match *self {
            Self::Join { version } => {
                b.push(1);
                b.extend(version.protocol.to_le_bytes());
                b.extend(version.rules.to_le_bytes());
                b.extend(version.content.to_le_bytes());
            }
            Self::Input {
                session,
                sequence,
                target,
                action,
            } => {
                b.push(2);
                for x in [session, sequence, target] {
                    b.extend(x.to_le_bytes());
                }
                b.push(action_code(action)?);
            }
        }
        write_frame(out, &b, REQUEST_BYTES)
    }
    pub fn receive(input: &mut impl Read) -> io::Result<Self> {
        let mut buf = [0; REQUEST_BYTES];
        let len = read_frame(input, &mut buf)?;
        let mut f = Fields(&buf[..len]);
        let request = match f.byte()? {
            1 => Self::Join {
                version: Version {
                    protocol: u16::from_le_bytes(f.take()?),
                    rules: u16::from_le_bytes(f.take()?),
                    content: f.word()?,
                },
            },
            2 => Self::Input {
                session: f.word()?,
                sequence: f.word()?,
                target: f.word()?,
                action: f.action()?,
            },
            _ => return Err(invalid()),
        };
        f.finish()?;
        Ok(request)
    }
}

impl Response {
    pub fn send(&self, out: &mut impl Write) -> io::Result<()> {
        let mut b = Vec::new();
        match self {
            Self::Refused => b.push(3),
            Self::Stale { sequence } => {
                b.push(4);
                b.extend(sequence.to_le_bytes());
            }
            Self::Joined {
                actor,
                session,
                boundary,
                state,
            } => {
                b.push(5);
                put_id(&mut b, *actor)?;
                b.extend(session.to_le_bytes());
                b.extend(boundary.to_le_bytes());
                b.extend(state);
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
                b.push(6);
                for x in [session, sequence, boundary] {
                    b.extend(x.to_le_bytes());
                }
                b.extend(state);
                b.push(accepted.len() as u8);
                for cmd in accepted {
                    put_id(&mut b, cmd.actor)?;
                    b.push(action_code(cmd.action)?);
                }
                b.push(events.len() as u8);
                for event in events {
                    match event {
                        Event::Death(id) => {
                            b.push(0);
                            put_id(&mut b, *id)?;
                        }
                        Event::Hit(h) => {
                            b.push(1);
                            put_id(&mut b, h.target)?;
                            put_id(&mut b, h.attacker)?;
                            b.extend(h.start.to_le_bytes());
                            b.push(h.window);
                        }
                    }
                }
            }
        }
        write_frame(out, &b, RESPONSE_BYTES)
    }

    pub fn receive(input: &mut impl Read) -> io::Result<Self> {
        let mut buf = [0; RESPONSE_BYTES];
        let len = read_frame(input, &mut buf)?;
        let mut f = Fields(&buf[..len]);
        let response = match f.byte()? {
            3 => Self::Refused,
            4 => Self::Stale {
                sequence: f.word()?,
            },
            5 => {
                let actor = f.id()?;
                let session = f.word()?;
                let boundary = f.word()?;
                let state = f.snapshot(boundary)?;
                Self::Joined {
                    actor,
                    session,
                    boundary,
                    state,
                }
            }
            6 => {
                let session = f.word()?;
                let sequence = f.word()?;
                let boundary = f.word()?;
                let state = f.snapshot(boundary)?;
                let mut accepted = Vec::new();
                for _ in 0..f.count(SLOTS)? {
                    let actor = f.id()?;
                    if accepted
                        .last()
                        .is_some_and(|c: &Command| c.actor.0 >= actor.0)
                    {
                        return Err(invalid());
                    }
                    accepted.push(Command {
                        actor,
                        action: f.action()?,
                    });
                }
                let mut events = Vec::new();
                for _ in 0..f.count(SLOTS * SLOTS)? {
                    events.push(match f.byte()? {
                        0 => Event::Death(f.id()?),
                        1 => {
                            let hit = Hit {
                                target: f.id()?,
                                attacker: f.id()?,
                                start: f.word()?,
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
