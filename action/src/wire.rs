//! Bounded stream framing for the local host experiment. A trusted adapter
//! pairs each stream with one seat before this protocol starts.
use crate::{
    Action, Command, Event, Id,
    session::{Delivery, Operation},
};
use std::io;
mod codec;

pub const REQUEST_BYTES: usize = 256;
pub const RESPONSE_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub protocol: u16,
    pub rules: u16,
    pub content: u32,
}

#[derive(Clone, Copy, Debug)]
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

#[derive(Debug)]
pub enum Response {
    Refused,
    Joined {
        actor: Id,
        session: u32,
        boundary: u32,
        state: [u8; crate::SAVE_BYTES],
    },
    Stale {
        sequence: u32,
    },
    Committed {
        session: u32,
        sequence: u32,
        boundary: u32,
        state: [u8; crate::SAVE_BYTES],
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
        let mut bytes = ok.clone();
        bytes[0] += 3;
        bytes.extend([1, 1, 0]);
        assert!(Request::receive(&mut bytes.as_slice()).is_err());
        let mut bytes = ok.clone();
        *bytes.last_mut().unwrap() = 255;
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

    #[test]
    fn reject_corrupt_or_mislabeled_commits() {
        use crate::{Arena, Command, Event, Hit, Side};
        let mut arena = Arena::default();
        let actor = arena.spawn(1, Side::Player, 3, 4, 10).unwrap();
        arena.step(&[]).unwrap();
        let message = Response::Committed {
            session: 1,
            sequence: 1,
            boundary: 1,
            state: arena.save(),
            accepted: vec![Command {
                actor,
                action: Action::Left,
            }],
            events: vec![
                Event::Death(actor),
                Event::Hit(Hit {
                    target: Id(2, 1),
                    attacker: actor,
                    start: 0,
                    window: 1,
                }),
            ],
        };
        let mut b = vec![];
        message.send(&mut b).unwrap();
        assert!(matches!(
            Response::receive(&mut b.as_slice()),
            Ok(Response::Committed { boundary: 1, .. })
        ));
        let commands = 15 + crate::SAVE_BYTES;
        for i in [
            2,
            11,
            15,
            commands,
            commands + 1,
            commands + 4,
            commands + 5,
            commands + 6,
            b.len() - 1,
        ] {
            let mut bad = b.clone();
            bad[i] = 255;
            assert!(Response::receive(&mut bad.as_slice()).is_err(), "byte {i}");
        }
        for i in 3..b.len() {
            let mut bad = b[..i].to_vec();
            bad[..2].copy_from_slice(&((i - 2) as u16).to_le_bytes());
            assert!(Response::receive(&mut bad.as_slice()).is_err());
        }
    }

    #[test]
    fn input_codes_match_the_wire_table() {
        for (code, action) in [
            (0, Action::Left),
            (1, Action::Right),
            (2, Action::Up),
            (3, Action::Down),
            (4, Action::Attack),
            (5, Action::Dodge),
        ] {
            let request = Request::Input {
                session: 1,
                sequence: 2,
                target: 3,
                action,
            };
            let mut bytes = Vec::new();
            request.send(&mut bytes).unwrap();
            assert_eq!(bytes, [14, 0, 2, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, code]);
            assert!(
                matches!(Request::receive(&mut bytes.as_slice()), Ok(Request::Input{action:a,..}) if a==action)
            );
        }
    }

    #[test]
    fn one_message_requires_exactly_one_unmodified_frame() {
        let mut storage = [0x55; 64];
        for request in [command(), Request::Join { version: VERSION }] {
            let mut stream = vec![];
            request.send(&mut stream).unwrap();
            let len = stream.len();
            for n in 0..len {
                assert_eq!(
                    request.encode_into(&mut storage[..n]).unwrap_err().kind(),
                    io::ErrorKind::WriteZero
                );
                assert!(Request::decode(&stream[..n]).is_err());
            }
            storage.fill(0x55);
            assert_eq!(request.encode_into(&mut storage[..len]).unwrap(), stream);
            assert!(storage[len..].iter().all(|v| *v == 0x55));
            let canonical = Request::decode(&stream).unwrap();
            assert_eq!(canonical.encode_into(&mut storage).unwrap(), stream);
            stream.push(0);
            assert!(Request::decode(&stream).is_err());
        }
    }

    #[test]
    fn largest_response_round_trips_and_short_storage_never_panics() {
        use crate::{Arena, Hit, SLOTS};
        let mut arena = Arena::default();
        arena.step(&[]).unwrap();
        let state = arena.save();
        let accepted = (0..SLOTS)
            .map(|slot| Command {
                actor: Id(slot as u8, 1),
                action: Action::Dodge,
            })
            .collect();
        let hit = Event::Hit(Hit {
            target: Id(1, 1),
            attacker: Id(0, 1),
            start: 0,
            window: 1,
        });
        let full = Response::Committed {
            session: 1,
            sequence: 2,
            boundary: 1,
            state,
            accepted,
            events: vec![hit; SLOTS * SLOTS],
        };
        let mut buf = [0; Response::MAX_ENCODED];
        assert_eq!(
            full.encode_into(&mut buf).unwrap().len(),
            Response::MAX_ENCODED
        );
        for reply in [
            full,
            Response::Refused,
            Response::Stale { sequence: 3 },
            Response::Joined {
                actor: Id(0, 1),
                session: 1,
                boundary: 1,
                state,
            },
        ] {
            let mut stream = vec![];
            reply.send(&mut stream).unwrap();
            for n in 0..stream.len() {
                assert_eq!(
                    reply.encode_into(&mut buf[..n]).unwrap_err().kind(),
                    io::ErrorKind::WriteZero
                );
                assert!(Response::decode(&stream[..n]).is_err());
            }
            assert_eq!(
                Response::decode(&stream)
                    .unwrap()
                    .encode_into(&mut buf)
                    .unwrap(),
                stream
            );
            stream.push(0);
            assert!(Response::decode(&stream).is_err());
        }
    }

    #[test]
    fn sends_coalesce_the_prefix_and_tolerate_short_writes() {
        #[derive(Default)]
        struct Sink {
            bytes: Vec<u8>,
            calls: usize,
            flushes: usize,
            limit: usize,
        }
        impl io::Write for Sink {
            fn write(&mut self, src: &[u8]) -> io::Result<usize> {
                self.calls += 1;
                let n = self.limit.min(src.len());
                self.bytes.extend_from_slice(&src[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.flushes += 1;
                Ok(())
            }
        }
        for limit in [3, 4096] {
            let mut sink = Sink {
                limit,
                ..Sink::default()
            };
            command().send(&mut sink).unwrap();
            assert_eq!(sink.calls, Request::MAX_ENCODED.div_ceil(limit));
            assert_eq!(sink.flushes, 1);
            let mut buf = [0; Request::MAX_ENCODED];
            assert_eq!(sink.bytes, command().encode_into(&mut buf).unwrap());
            let invalid = Response::Joined {
                actor: Id(9, 0),
                session: 1,
                boundary: 0,
                state: [0; crate::SAVE_BYTES],
            };
            assert!(invalid.send(&mut sink).is_err());
            assert_eq!(sink.bytes.len(), Request::MAX_ENCODED);
            assert_eq!(sink.flushes, 1);
        }
    }

    #[test]
    fn stream_errors_do_not_retry_sent_bytes_or_flush_partial_messages() {
        #[derive(Default)]
        struct Sink {
            data: Vec<u8>,
            remaining: usize,
            interrupted: bool,
            flushes: usize,
        }

        impl io::Write for Sink {
            fn write(&mut self, src: &[u8]) -> io::Result<usize> {
                if !self.interrupted && !self.data.is_empty() {
                    self.interrupted = true;
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let n = self.remaining.min(src.len()).min(2);
                self.data.extend_from_slice(&src[..n]);
                self.remaining -= n;
                Ok(n)
            }

            fn flush(&mut self) -> io::Result<()> {
                self.flushes += 1;
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }

        let mut buf = [0; Request::MAX_ENCODED];
        let expected = command().encode_into(&mut buf).unwrap();
        for stop in 0..=expected.len() {
            let mut sink = Sink {
                remaining: stop,
                ..Sink::default()
            };
            let error = command().send(&mut sink).unwrap_err().kind();
            assert_eq!(sink.data, &expected[..stop]);
            if stop == expected.len() {
                assert!(sink.interrupted);
                assert_eq!(error, io::ErrorKind::BrokenPipe);
                assert_eq!(sink.flushes, 1);
            } else {
                assert_eq!(error, io::ErrorKind::WriteZero);
                assert_eq!(sink.flushes, 0);
            }
        }
    }

    #[test]
    fn invalid_actor_references_and_short_buffers_never_publish_a_frame() {
        let mut storage = [0x5a; Response::MAX_ENCODED];
        let state = crate::Arena::default().save();
        for actor in [Id(0, 0), Id(crate::SLOTS as u8, 1), Id(u8::MAX, u16::MAX)] {
            let joined = Response::Joined {
                actor,
                session: 1,
                boundary: 0,
                state,
            };
            assert_eq!(
                joined.encode_into(&mut storage).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(storage[..2], [0x5a; 2]);
            let mut bytes = vec![];
            Response::Joined {
                actor: Id(0, 1),
                session: 1,
                boundary: 0,
                state,
            }
            .send(&mut bytes)
            .unwrap();
            bytes[3] = actor.0;
            bytes[4..6].copy_from_slice(&actor.1.to_le_bytes());
            assert_eq!(
                Response::decode(&bytes).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        for n in 0..Request::MAX_ENCODED {
            storage.fill(0x5a);
            assert_eq!(
                command().encode_into(&mut storage[..n]).unwrap_err().kind(),
                io::ErrorKind::WriteZero
            );
            assert_eq!(storage[..2], [0x5a; 2]);
            assert!(storage[n..].iter().all(|&b| b == 0x5a));
        }
    }
}
