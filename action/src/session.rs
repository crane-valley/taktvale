//! Transport-independent tick admission. The host supplies authenticated
//! actor bindings and serializes link changes and input deliveries.
use crate::{Action, Arena, Command, Error, Frame, Id, SLOTS, Side};
use serde::{Deserialize, Serialize};

pub const WINDOW: usize = 13;
pub const ATTEMPTS: u8 = 4;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum Operation {
    Input { target: u32, action: Action },
    Disconnect,
    Reconnect,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub session: u32,
    pub actor: Id,
    pub connection: u32,
    pub operation: Operation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Receipt {
    Queued,
    Duplicate,
    Conflict,
    Late,
    TooEarly,
    RateLimited,
    StaleSession,
    UnknownPlayer,
    StaleConnection,
    Offline,
    Disconnected,
    Reconnected,
    AlreadyConnected,
    GenerationLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Missing,
    Conflict,
    Offline,
    Busy,
    Dead,
    Accepted(Action),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Record {
    pub actor: Id,
    pub connection: u32,
    pub decision: Decision,
}

#[derive(Clone, Copy, Default)]
enum Pending {
    #[default]
    Empty,
    One(Action),
    Conflict,
}

#[derive(Clone, Copy)]
struct Seat {
    id: Id,
    connection: u32,
    online: bool,
    attempts: u8,
    queue: [Pending; WINDOW],
}

pub struct Session {
    id: u32,
    arena: Arena,
    seats: [Option<Seat>; SLOTS],
}

const _: () = assert!(std::mem::size_of::<Session>() <= 65_536);

impl Session {
    /// Start a fresh session with the current player IDs and connection 1.
    pub fn new(id: u32, arena: Arena) -> Self {
        let mut seats = [None; SLOTS];
        for (actor, f) in arena.living() {
            if f.side == Side::Player {
                seats[usize::from(actor.0)] = Some(Seat {
                    id: actor,
                    connection: 1,
                    online: true,
                    attempts: 0,
                    queue: [Pending::Empty; WINDOW],
                });
            }
        }
        Self { id, arena, seats }
    }

    pub fn boundary(&self) -> u32 {
        self.arena.tick
    }

    pub fn snapshot(&self) -> [u8; crate::SAVE_BYTES] {
        self.arena.save()
    }

    pub fn deliver(&mut self, delivery: Delivery) -> Receipt {
        use Receipt::*;
        if delivery.session != self.id {
            return StaleSession;
        }
        let Some(seat) = self
            .seats
            .get_mut(usize::from(delivery.actor.0))
            .and_then(Option::as_mut)
            .filter(|s| s.id == delivery.actor)
        else {
            return UnknownPlayer;
        };
        if delivery.connection != seat.connection {
            return StaleConnection;
        }
        match delivery.operation {
            Operation::Disconnect if !seat.online => Offline,
            Operation::Disconnect => {
                seat.online = false;
                seat.queue.fill(Pending::Empty);
                Disconnected
            }
            Operation::Reconnect if seat.online => AlreadyConnected,
            Operation::Reconnect => {
                let Some(generation) = seat.connection.checked_add(1) else {
                    return GenerationLimit;
                };
                seat.connection = generation;
                seat.online = true;
                Reconnected
            }
            Operation::Input { .. } if !seat.online => Offline,
            Operation::Input { target, action } => {
                if seat.attempts >= ATTEMPTS {
                    return RateLimited;
                }
                seat.attempts += 1;
                let Some(offset) = target.checked_sub(self.arena.tick) else {
                    return Late;
                };
                let Some(pending) = seat.queue.get_mut(offset as usize) else {
                    return TooEarly;
                };
                match *pending {
                    Pending::Empty => {
                        *pending = Pending::One(action);
                        Queued
                    }
                    Pending::One(previous) if action == previous => Duplicate,
                    _ => {
                        *pending = Pending::Conflict;
                        Conflict
                    }
                }
            }
        }
    }

    /// Close one inbox and step exactly once. A failed step leaves the inbox intact.
    pub fn advance(&mut self) -> Result<(Frame, Vec<Record>), Error> {
        let mut records = Vec::with_capacity(SLOTS);
        let mut inputs = Vec::with_capacity(SLOTS);
        for seat in self.seats.iter().flatten() {
            let decision = match seat.queue[0] {
                _ if !seat.online => Decision::Offline,
                Pending::Empty => Decision::Missing,
                Pending::Conflict => Decision::Conflict,
                Pending::One(action) => match self.arena.get(seat.id) {
                    Err(_) => Decision::Dead,
                    Ok(f) if f.busy(self.arena.tick) => Decision::Busy,
                    Ok(_) => {
                        inputs.push(Command {
                            actor: seat.id,
                            action,
                        });
                        Decision::Accepted(action)
                    }
                },
            };
            records.push(Record {
                actor: seat.id,
                connection: seat.connection,
                decision,
            });
        }
        let frame = self.arena.step(&inputs)?;
        for seat in self.seats.iter_mut().flatten() {
            seat.queue.rotate_left(1);
            seat.queue[WINDOW - 1] = Pending::Empty;
            seat.attempts = 0;
        }
        Ok((frame, records))
    }
}
