//! All operation codes and byte positions are independent of Rust enum layouts.
use super::*;
use crate::camp::{Item, Structure};

pub(super) const BYTES: usize = 24;

pub(super) fn encode(input: Input) -> [u8; BYTES] {
    let mut out = [0; BYTES];
    let zero = Key(0, 0, 0);
    let (tag, key, object, meta, count) = match input {
        Input::Issue(Request { id, task }) => match task {
            Task::Walk([x, z]) => (1, id, 0, x as u8, z as u8),
            Task::Gather(target) => (2, id, target, 0, 0),
            Task::Craft(item) => (3, id, 0, goods(item), 0),
            Task::Build { kind, at: [x, z] } => {
                let building = match kind {
                    Structure::Hearth => 1,
                    Structure::Storehouse => 2,
                    Structure::Cabin => 3,
                };
                (4, id, u32::from(x) | (u32::from(z) << 16), building, 0)
            }
            Task::Give { to, item, count } => (5, id, to, goods(item), count),
            Task::Take { from, item, count } => (6, id, from, goods(item), count),
            Task::Eat => (7, id, 0, 0, 0),
        },
        Input::Ack(id) => (8, id, 0, 0, 0),
        Input::Advance(n) => (9, zero, n, 0, 0),
        Input::Set { chunk, mode } => {
            let code = match mode {
                Mode::Active => 1,
                Mode::Low => 2,
                Mode::Sleep => 3,
                Mode::Unloaded => 4,
            };
            (10, zero, 0, chunk, code)
        }
        Input::Renew { player, generation } => (11, Key(player, generation, 0), 0, 0, 0),
    };
    out[..3].copy_from_slice(&[tag, meta, count]);
    for (field, value) in out[4..20]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([key.0, key.1, key.2, object])
    {
        *field = value.to_le_bytes();
    }
    out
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
    let parts: &[u8; BYTES] = bytes
        .try_into()
        .map_err(|_| invalid("Expected one settlement input"))?;
    let [_, player, generation, number, object, _] = parts
        .as_chunks::<4>()
        .0
        .first_chunk::<6>()
        .unwrap()
        .map(u32::from_le_bytes);
    let id = Key(player, generation, number);
    let [tag, meta, count] = *parts.first_chunk::<3>().unwrap();
    let order = |task| Input::Issue(Request { id, task });
    let input = match tag {
        1 => order(Task::Walk([meta as i8, count as i8])),
        2 => order(Task::Gather(object)),
        3 => order(Task::Craft(item(meta)?)),
        4 => order(Task::Build {
            at: [object as u16, (object >> 16) as u16],
            kind: match meta {
                1 => Structure::Hearth,
                2 => Structure::Storehouse,
                3 => Structure::Cabin,
                _ => return Err(invalid("Invalid building type")),
            },
        }),
        5 => order(Task::Give {
            to: object,
            item: item(meta)?,
            count,
        }),
        6 => order(Task::Take {
            from: object,
            item: item(meta)?,
            count,
        }),
        7 => order(Task::Eat),
        8 => Input::Ack(id),
        9 => Input::Advance(object),
        10 => Input::Set {
            chunk: meta,
            mode: match count {
                1 => Mode::Active,
                2 => Mode::Low,
                3 => Mode::Sleep,
                4 => Mode::Unloaded,
                _ => return Err(invalid("Invalid region mode")),
            },
        },
        11 => Input::Renew { player, generation },
        _ => return Err(invalid("Unknown settlement operation")),
    };
    if !input.valid() || &encode(input) != parts {
        return Err(invalid("Invalid or noncanonical settlement operation"));
    }
    Ok(input)
}
