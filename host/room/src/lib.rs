//! Shared Linux transport and independent Room validator for the viewer and test runner.
#![forbid(unsafe_code)]

mod pipe;
use anyhow::Result;
pub use pipe::Pipe;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use taktvale_history::{Error, History, Ticket};

pub type Board = [u8; 192];
pub type Point = (i32, i32);
pub const TILE: i32 = 4096;
pub const BODY: i32 = 2048;
pub const XMAX: i32 = 16 * TILE - BODY;
pub const YMAX: i32 = 12 * TILE - BODY;

// The oracle visits every unit and inspects every cell of the box.
pub fn legal(m: &Board, (x, y): Point) -> bool {
    (0..=XMAX).contains(&x)
        && (0..=YMAX).contains(&y)
        && (y / TILE..=(y + BODY - 1) / TILE).all(|row| {
            (x / TILE..=(x + BODY - 1) / TILE).all(|col| m[(row * 16 + col) as usize] != 1)
        })
}

pub fn walk(m: &Board, mut p: Point, bits: u8) -> Point {
    let bit = |mask: u8| i32::from(bits & mask != 0);
    for (dx, dy) in [(bit(2) - bit(1), 0), (0, bit(8) - bit(4))] {
        if (dx, dy) == (0, 0) {
            continue;
        }
        for _ in 0..512 {
            let next = (p.0 + dx, p.1 + dy);
            if !legal(m, next) {
                break;
            }
            p = next;
        }
    }
    p
}

pub fn fixture() -> Board {
    let mut m = [0; 192];
    m[68] = 1;
    m[85] = 1;
    m[35] = 2;
    m[38] = 3;
    m
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct State {
    pub tick: u32,
    pub a: Point,
    pub b: Point,
    pub latch: bool,
    pub done: bool,
}
pub type Slot = (State, [u8; 2]);
pub const SPAWN: State = State {
    tick: 0,
    a: (9216, 9216),
    b: (29696, 9216),
    latch: false,
    done: false,
};
impl State {
    pub fn on(self, m: &Board, device: u8) -> bool {
        [self.a, self.b]
            .iter()
            .any(|&(x, y)| m[((y + 1024) / 4096 * 16 + (x + 1024) / 4096) as usize] == device)
    }
    pub fn step(self, m: &Board, key: u8) -> Slot {
        let mut s = Self {
            tick: self.tick.checked_add(1).unwrap(),
            ..self
        };
        if s.done {
            return (s, [0, 0]);
        }
        s.a = walk(m, s.a, key & 15);
        s.b = walk(m, s.b, key >> 4);
        let mut toggle = 0;
        if s.on(m, 2) && !self.on(m, 2) {
            s.latch = !s.latch;
            toggle = 1 + u8::from(s.latch);
        }
        s.done = s.latch && s.on(m, 3);
        (s, [toggle, u8::from(s.done)])
    }
    pub fn encode(self) -> [u8; 22] {
        let mut bytes = [0; 22];
        bytes[..4].copy_from_slice(&self.tick.to_le_bytes());
        for (dst, value) in bytes[4..20]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([self.a.0, self.a.1, self.b.0, self.b.1])
        {
            dst.copy_from_slice(&value.to_le_bytes());
        }
        bytes[20] = self.latch.into();
        bytes[21] = self.done.into();
        bytes
    }
    pub fn request(self, m: &Board, key: u8, id: u64) -> [u8; 246] {
        let mut q = [0; 246];
        q[..8].copy_from_slice(b"RD2D\x01\x01\x00\x01");
        q[8..16].copy_from_slice(&id.to_le_bytes());
        q[16..208].copy_from_slice(m);
        q[208..230].copy_from_slice(&self.encode());
        q[230] = key;
        q
    }
}

pub fn reply(q: &[u8; 246], status: u8, slot: Option<Slot>) -> [u8; 400] {
    let mut r = [0; 400];
    r[..8].copy_from_slice(b"RD2D\x01\x02\x00\x00");
    r[6] = status;
    r[8..16].copy_from_slice(&q[8..16]);
    if let Some((state, events)) = slot {
        r[7] = 1;
        r[16..38].copy_from_slice(&state.encode());
        r[38..40].copy_from_slice(&events);
    }
    r
}

pub type Timeline = History<State, u8, [u8; 2]>;
pub fn decode(raw: &[u8]) -> State {
    let word = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    State {
        tick: word(0),
        a: (word(4) as i32, word(8) as i32),
        b: (word(12) as i32, word(16) as i32),
        latch: raw[20] == 1,
        done: raw[21] == 1,
    }
}

pub fn request(m: &Board, s: State, keys: &[u8], id: u64) -> [u8; 246] {
    assert!((1..=16).contains(&keys.len()));
    let mut q = s.request(m, keys[0], id);
    q[7] = keys.len() as u8;
    q[230..230 + keys.len()].copy_from_slice(keys);
    q
}

pub fn reference(m: &Board, mut s: State, keys: &[u8]) -> Vec<Slot> {
    keys.iter()
        .map(|&k| {
            let v = s.step(m, k);
            s = v.0;
            v
        })
        .collect()
}

pub fn expected(q: &[u8; 246], slots: &[Slot]) -> [u8; 400] {
    let mut r = reply(q, 0, None);
    r[7] = slots.len() as u8;
    for (out, (s, e)) in r[16..].as_chunks_mut::<24>().0.iter_mut().zip(slots) {
        out[..22].copy_from_slice(&s.encode());
        out[22..].copy_from_slice(e);
    }
    r
}

pub fn validate(q: &[u8; 246], r: &[u8; 400], trace: &[Slot]) -> Result<Vec<Slot>, Error> {
    if matches!(r[6], 1 | 2) && *r == reply(q, r[6], None) {
        return Err(Error::Rejected);
    }
    if *r != expected(q, trace) {
        return Err(Error::Stale);
    }
    Ok(r[16..]
        .as_chunks::<24>()
        .0
        .iter()
        .take(trace.len())
        .map(|slot| (decode(slot), [slot[22], slot[23]]))
        .collect())
}

pub struct Client {
    worker: PathBuf,
    pipe: Option<Pipe>,
    map: Board,
    pub history: Timeline,
}

impl Client {
    pub fn new(worker: &Path, map: Board, s: State) -> Self {
        Self {
            worker: worker.to_owned(),
            pipe: None,
            map,
            history: Timeline::new(s.tick, s),
        }
    }

    pub fn send(&mut self, mut t: Ticket) -> Result<(), Error> {
        loop {
            let (s, keys) = self.history.request(t)?;
            let q = request(&self.map, s, keys, t.id);
            let trace = reference(&self.map, s, keys);
            let deadline = Instant::now()
                + Duration::from_millis(if self.pipe.is_none() { 5000 } else { 250 });
            let result = (|| -> Result<_> {
                if self.pipe.is_none() {
                    self.pipe = Some(Pipe::start(&self.worker)?);
                }
                self.pipe.as_mut().unwrap().exchange(&q, deadline)
            })();
            match result
                .map_err(|_| Error::Stale)
                .and_then(|r| validate(&q, &r, &trace))
            {
                Ok(slots) => return self.history.commit(t, slots),
                Err(Error::Rejected) => {
                    self.history.reject(t)?;
                    return Err(Error::Rejected);
                }
                Err(_) => {
                    self.pipe = None;
                    t = self.history.failed(t)?;
                }
            }
        }
    }
    pub fn append(&mut self, keys: &[u8]) -> Result<()> {
        let ticket = self.history.append(keys).map_err(problem)?;
        self.send(ticket).map_err(problem)
    }
    pub fn edit(&mut self, tick: u32, value: u8) -> Result<()> {
        let ticket = self.history.edit(tick, value).map_err(problem)?;
        self.send(ticket).map_err(problem)
    }
}

pub fn problem(e: Error) -> anyhow::Error {
    anyhow::anyhow!("History: {e:?}")
}

impl Client {
    pub fn board(&self) -> &Board {
        &self.map
    }
    pub fn pid(&self) -> Option<u32> {
        self.pipe.as_ref().map(Pipe::pid)
    }
    pub fn terminate(&mut self) -> Result<()> {
        self.pipe
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("No active worker"))?
            .terminate()
    }
    pub fn reconnect(&mut self, path: &Path) {
        self.pipe = None;
        self.worker = path.to_owned();
    }
    pub fn confirm(&mut self) -> Result<Vec<(u32, [u8; 2])>> {
        self.history.confirm(self.history.cursor()).map_err(problem)
    }
}
