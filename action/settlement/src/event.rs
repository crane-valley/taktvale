use crate::{exchange::Exchange, *};
use std::io;
use taktvale_host::{
    binary::{self, Reader, WriteResult, Writer},
    invalid,
    journal::{Hash, World},
};

const INPUT: usize = 16;
const WALK: u8 = 1;
const GATHER: u8 = 2;
const CRAFT: u8 = 3;
const BUILD: u8 = 4;
const GIVE: u8 = 5;
const TAKE: u8 = 6;
const EAT: u8 = 7;
const ACK: u8 = 8;
const ADVANCE: u8 = 9;
const SET: u8 = 10;
const RENEW: u8 = 11;
const FREIGHT: u8 = 12;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Input(Input),
    Freight(Exchange),
}

impl World for Camp {
    const FORMAT: [u8; 8] = *b"ALDER-03";
    const RULES: Hash = *include_bytes!(concat!(env!("OUT_DIR"), "/rules.sha256"));
    const CHECK: u64 = 1;
    type Event = Event;
    type Effect = Reply;

    fn start(bytes: &[u8]) -> io::Result<Self> {
        let map = Map::read(bytes).map_err(invalid)?;
        if serde_json::to_vec(&map)? != bytes {
            return Err(invalid("Noncanonical settlement map"));
        }
        Self::new(map).map_err(invalid)
    }

    fn write(event: Event, out: &mut Writer<'_>) -> WriteResult<()> {
        match event {
            Event::Input(input) if input.valid() => write_input(input, out),
            Event::Input(_) => Err(io::ErrorKind::InvalidInput),
            Event::Freight(exchange) => {
                out.byte(FREIGHT)?;
                exchange.write(out)
            }
        }
    }

    fn read(bytes: &[u8]) -> io::Result<Event> {
        match bytes.split_first() {
            Some((&FREIGHT, rest)) => Exchange::read(rest).map(Event::Freight),
            _ => decode_input(bytes).map(Event::Input),
        }
    }

    fn apply(&mut self, event: Event) -> io::Result<Reply> {
        match event {
            Event::Input(input) => Ok(self.apply(input)),
            Event::Freight(exchange) => {
                exchange.apply(self).map_err(invalid)?;
                Ok(Reply::new(Status::Updated))
            }
        }
    }

    fn digest(&self) -> Hash {
        Sha256::digest(serde_json::to_vec(self).unwrap()).into()
    }
}

fn write_input(input: Input, out: &mut Writer<'_>) -> WriteResult<()> {
    let zero = Key(0, 0, 0);
    let (tag, key, object, meta, count) = match input {
        Input::Issue(Request { id, task }) => match task {
            Task::Walk([x, z]) => (WALK, id, 0, x as u8, z as u8),
            Task::Gather(target) => (GATHER, id, target, 0, 0),
            Task::Craft(item) => (CRAFT, id, 0, goods(item), 0),
            Task::Build { kind, at: [x, z] } => {
                let building = match kind {
                    Structure::Hearth => 1,
                    Structure::Storehouse => 2,
                    Structure::Cabin => 3,
                };
                (BUILD, id, u32::from(x) | (u32::from(z) << 16), building, 0)
            }
            Task::Give { to, item, count } => (GIVE, id, to, goods(item), count),
            Task::Take { from, item, count } => (TAKE, id, from, goods(item), count),
            Task::Eat => (EAT, id, 0, 0, 0),
        },
        Input::Ack(id) => (ACK, id, 0, 0, 0),
        Input::Advance(n) => (ADVANCE, zero, n, 0, 0),
        Input::Set { chunk, mode } => {
            let code = match mode {
                Mode::Active => 1,
                Mode::Low => 2,
                Mode::Sleep => 3,
                Mode::Unloaded => 4,
            };
            (SET, zero, 0, chunk, code)
        }
        Input::Renew { player, generation } => (RENEW, Key(player, generation, 0), 0, 0, 0),
    };
    let player = u8::try_from(key.0).map_err(|_| io::ErrorKind::InvalidInput)?;
    out.put(&[tag, meta, count, player])?;
    out.u32(key.1)?;
    out.u32(key.2)?;
    out.u32(object)
}

pub fn encode_input(input: Input) -> io::Result<[u8; INPUT]> {
    if !input.valid() {
        return Err(invalid("Invalid settlement operation"));
    }
    Ok(binary::fixed(|out| write_input(input, out))?)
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

pub fn decode_input(bytes: &[u8]) -> io::Result<Input> {
    let mut fields = Reader::new(bytes);
    let [tag, meta, count, player] = fields.array()?;
    let player = player.into();
    let id = Key(player, fields.u32()?, fields.u32()?);
    let object = fields.u32()?;
    fields.finish()?;
    let order = |task| Input::Issue(Request { id, task });
    let input = match tag {
        WALK => order(Task::Walk([meta as i8, count as i8])),
        GATHER => order(Task::Gather(object)),
        CRAFT => order(Task::Craft(item(meta)?)),
        BUILD => order(Task::Build {
            at: [object as u16, (object >> 16) as u16],
            kind: match meta {
                1 => Structure::Hearth,
                2 => Structure::Storehouse,
                3 => Structure::Cabin,
                _ => return Err(invalid("Invalid building type")),
            },
        }),
        GIVE => order(Task::Give {
            to: object,
            item: item(meta)?,
            count,
        }),
        TAKE => order(Task::Take {
            from: object,
            item: item(meta)?,
            count,
        }),
        EAT => order(Task::Eat),
        ACK => Input::Ack(id),
        ADVANCE => Input::Advance(object),
        SET => Input::Set {
            chunk: meta,
            mode: match count {
                1 => Mode::Active,
                2 => Mode::Low,
                3 => Mode::Sleep,
                4 => Mode::Unloaded,
                _ => return Err(invalid("Invalid region mode")),
            },
        },
        RENEW => Input::Renew {
            player,
            generation: id.1,
        },
        _ => return Err(invalid("Unknown settlement operation")),
    };
    if !input.valid() || encode_input(input)? != bytes {
        return Err(invalid("Invalid or noncanonical settlement operation"));
    }
    Ok(input)
}
