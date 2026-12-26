//! All operation codes and byte positions are independent of Rust enum layouts.
use super::*;
use crate::camp::{Item, Structure};
use crate::frames::{DecodeError, SettlementInputV1 as Frame, SettlementInputV1Tag as Op};

pub(super) const BYTES: usize = Frame::BYTES;

pub(super) fn encode(input: Input) -> [u8; BYTES] {
    let zero = Key(0, 0, 0);
    let (tag, key, object, meta, count) = match input {
        Input::Issue(Request { id, task }) => match task {
            Task::Walk([x, z]) => (Op::Walk, id, 0, x as u8, z as u8),
            Task::Gather(target) => (Op::Gather, id, target, 0, 0),
            Task::Craft(item) => (Op::Craft, id, 0, goods(item), 0),
            Task::Build { kind, at: [x, z] } => {
                let building = match kind {
                    Structure::Hearth => 1,
                    Structure::Storehouse => 2,
                    Structure::Cabin => 3,
                };
                (
                    Op::Build,
                    id,
                    u32::from(x) | (u32::from(z) << 16),
                    building,
                    0,
                )
            }
            Task::Give { to, item, count } => (Op::Give, id, to, goods(item), count),
            Task::Take { from, item, count } => (Op::Take, id, from, goods(item), count),
            Task::Eat => (Op::Eat, id, 0, 0, 0),
        },
        Input::Ack(id) => (Op::Ack, id, 0, 0, 0),
        Input::Advance(n) => (Op::Advance, zero, n, 0, 0),
        Input::Set { chunk, mode } => {
            let code = match mode {
                Mode::Active => 1,
                Mode::Low => 2,
                Mode::Sleep => 3,
                Mode::Unloaded => 4,
            };
            (Op::Set, zero, 0, chunk, code)
        }
        Input::Renew { player, generation } => (Op::Renew, Key(player, generation, 0), 0, 0, 0),
    };
    Frame {
        tag,
        meta,
        count,
        player: key.0,
        generation: key.1,
        number: key.2,
        object,
    }
    .encode()
}
fn goods(item: Item) -> u8 {
    match item {
        Item::Timber => 1,
        Item::Stone => 2,
        Item::Fruit => 3,
        Item::Board => 4,
        Item::Axe => 5,
    }
}
fn item(code: u8) -> io::Result<Item> {
    match code {
        1 => Ok(Item::Timber),
        2 => Ok(Item::Stone),
        3 => Ok(Item::Fruit),
        4 => Ok(Item::Board),
        5 => Ok(Item::Axe),
        _ => Err(invalid("Invalid inventory item")),
    }
}
pub(super) fn decode(bytes: &[u8]) -> io::Result<Input> {
    let Frame {
        tag,
        meta,
        count,
        player,
        generation,
        number,
        object,
    } = Frame::decode(bytes).map_err(|err| {
        invalid(match err {
            DecodeError::Length => "Expected one settlement input",
            DecodeError::Tag => "Unknown settlement operation",
            DecodeError::Reserved => "Invalid or noncanonical settlement operation",
        })
    })?;
    let id = Key(player, generation, number);
    let order = |task| Input::Issue(Request { id, task });
    let input = match tag {
        Op::Walk => order(Task::Walk([meta as i8, count as i8])),
        Op::Gather => order(Task::Gather(object)),
        Op::Craft => order(Task::Craft(item(meta)?)),
        Op::Build => order(Task::Build {
            at: [object as u16, (object >> 16) as u16],
            kind: match meta {
                1 => Structure::Hearth,
                2 => Structure::Storehouse,
                3 => Structure::Cabin,
                _ => return Err(invalid("Invalid building type")),
            },
        }),
        Op::Give => order(Task::Give {
            to: object,
            item: item(meta)?,
            count,
        }),
        Op::Take => order(Task::Take {
            from: object,
            item: item(meta)?,
            count,
        }),
        Op::Eat => order(Task::Eat),
        Op::Ack => Input::Ack(id),
        Op::Advance => Input::Advance(object),
        Op::Set => Input::Set {
            chunk: meta,
            mode: match count {
                1 => Mode::Active,
                2 => Mode::Low,
                3 => Mode::Sleep,
                4 => Mode::Unloaded,
                _ => return Err(invalid("Invalid region mode")),
            },
        },
        Op::Renew => Input::Renew { player, generation },
    };
    if !input.valid() || encode(input) != bytes {
        return Err(invalid("Invalid or noncanonical settlement operation"));
    }
    Ok(input)
}
