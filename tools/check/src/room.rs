pub mod replay;
use crate::{
    io,
    movement::{Board, Cases, Point, fixture, walk},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct State {
    tick: u32,
    a: Point,
    b: Point,
    latch: bool,
    done: bool,
}
type Slot = (State, [u8; 2]);
const SPAWN: State = State {
    tick: 0,
    a: (9216, 9216),
    b: (29696, 9216),
    latch: false,
    done: false,
};
const MAX: u32 = u32::MAX;
const ID: u64 = 0xfedcba9876543210;

impl State {
    fn on(self, m: &Board, device: u8) -> bool {
        [self.a, self.b]
            .iter()
            .any(|&(x, y)| m[((y + 1024) / 4096 * 16 + (x + 1024) / 4096) as usize] == device)
    }
    fn step(self, m: &Board, key: u8) -> Slot {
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
    fn encode(self) -> [u8; 22] {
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
    fn request(self, m: &Board, key: u8, id: u64) -> [u8; 246] {
        let mut q = [0; 246];
        q[..8].copy_from_slice(b"RD2D\x01\x01\x00\x01");
        q[8..16].copy_from_slice(&id.to_le_bytes());
        q[16..208].copy_from_slice(m);
        q[208..230].copy_from_slice(&self.encode());
        q[230] = key;
        q
    }
}

fn reply(q: &[u8; 246], status: u8, slot: Option<Slot>) -> [u8; 400] {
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

struct Probe<'a> {
    worker: &'a Path,
    counts: BTreeMap<&'static str, usize>,
    id: u64,
}

impl Probe<'_> {
    fn check(
        &mut self,
        label: &'static str,
        data: &[u8],
        code: i32,
        expected: &[u8],
    ) -> Result<()> {
        let count = self.counts.entry(label).or_default();
        *count += 1;
        io::expect(self.worker, data, code, expected)
            .with_context(|| format!("{label} case {count}"))?;
        Ok(())
    }
    fn error(&mut self, label: &'static str, q: &[u8; 246], status: u8) -> Result<()> {
        self.check(label, q, 0, &reply(q, status, None))
    }
    fn tick(&mut self, label: &'static str, m: &Board, s: State, key: u8) -> Result<Slot> {
        self.id += 1;
        let q = s.request(m, key, self.id);
        let slot = s.step(m, key);
        self.check(label, &q, 0, &reply(&q, 0, Some(slot)))?;
        Ok(slot)
    }
    fn replay(&mut self, m: &Board) -> Result<()> {
        let mut history: Vec<Slot> = Vec::new();
        for (last, edit, x, events) in [
            ([0x12, 0x12], 0, 46, vec![(3, [2, 0]), (4, [0, 1])]),
            ([0x10, 0x12], 3, 44, vec![(4, [2, 1])]),
            ([0x10, 0x10], 4, 42, vec![]),
        ] {
            let mut keys = [0; 12];
            keys[..3].fill(0x12);
            keys[3..5].copy_from_slice(&last);
            history.truncate(edit);
            let mut s = history.last().map_or(SPAWN, |e| e.0);
            for key in &keys[edit..] {
                let slot = self.tick("suffix", m, s, *key)?;
                history.push(slot);
                s = slot.0;
            }
            let mut fresh = SPAWN;
            let mut observed = Vec::new();
            for (t, key) in keys.into_iter().enumerate() {
                let slot = self.tick("fresh", m, fresh, key)?;
                ensure!(slot == history[t], "Stale suffix at {t}");
                fresh = slot.0;
                if slot.1 != [0, 0] {
                    observed.push((t, slot.1));
                }
            }
            ensure!(
                observed == events
                    && s == State {
                        tick: 12,
                        a: (x * 256, 9216),
                        b: (106 * 256, 9216),
                        latch: !events.is_empty(),
                        done: !events.is_empty()
                    },
                "Wrong fixture outcome after {edit}"
            );
        }
        Ok(())
    }
    fn devices(&mut self, m: &Board) -> Result<()> {
        let (edge, door) = (11264, 23552);
        for (label, x, u, latch, key, want) in [
            ("simultaneous", edge - 1, edge - 1, false, 0x22, [2, 0]),
            ("handoff", edge, edge - 1, false, 0x21, [0, 0]),
            ("held", edge, edge, true, 2, [0, 0]),
            ("toggle-off", edge - 1, door - 1, true, 0x22, [1, 0]),
            ("both-events", edge - 1, door, false, 2, [2, 1]),
            ("last-unit", edge - 512, door - 512, false, 0x22, [2, 1]),
            ("one-short", edge - 513, door - 512, false, 0x22, [0, 0]),
            ("exit", 0, door - 1, true, 0x20, [0, 1]),
        ] {
            let s = State {
                tick: 1,
                a: (x, 9216),
                b: (u, 9216),
                latch,
                done: false,
            };
            ensure!(
                self.tick(label, m, s, key)?.1 == want,
                "Unexpected events for {label}"
            );
        }
        let last = State {
            tick: MAX - 1,
            a: (edge - 1, 9216),
            b: (door, 9216),
            ..SPAWN
        };
        self.tick(
            "frozen",
            m,
            State {
                a: (edge, 9216),
                latch: true,
                done: true,
                ..last
            },
            0x88,
        )?;
        self.tick("last-tick", m, last, 2)?;
        self.tick(
            "all-edges",
            m,
            State {
                tick: 0x01020304,
                a: (0, 0),
                b: (63488, 47104),
                ..SPAWN
            },
            0xa5,
        )?;
        Ok(())
    }
    fn invalid(&mut self, m: &Board) -> Result<()> {
        let data = SPAWN.request(m, 0, ID);
        self.check("empty", &[], 0, &[])?;
        for i in 1..246 {
            self.check("truncated", &data[..i], 1, &[])?;
        }
        let change = |i, value| {
            let mut q = data;
            q[i] = value;
            q
        };
        for i in 0..6 {
            self.check("framing", &change(i, 255), 1, &[])?;
        }
        for (i, value) in [(6, 1), (7, 0), (7, 255), (7, 17), (228, 2), (229, 255)] {
            self.error("bad-field", &change(i, value), 1)?;
        }
        for i in 231..246 {
            self.error("padding", &change(i, 1), 1)?;
        }
        for i in 0..192 {
            self.error("unknown-cell", &change(16 + i, 4), 1)?;
        }
        for (i, v) in [(35, 0), (38, 0), (2, 2), (191, 3), (34, 1), (39, 1)] {
            self.error("terrain", &change(16 + i, v), 1)?;
        }
        for (from, to) in [(35, 34), (38, 39)] {
            let mut q = change(16 + from, 0);
            q[16 + to] = m[from];
            self.error("spawn-device", &q, 1)?;
        }
        let live = State {
            tick: 1,
            a: (0, 0),
            b: (0, 0),
            ..SPAWN
        };
        for s in [
            State {
                a: (9217, 9216),
                ..SPAWN
            },
            State {
                latch: true,
                ..SPAWN
            },
            State { a: (-1, 0), ..live },
            State {
                a: (63489, 0),
                ..live
            },
            State {
                b: (0, 47105),
                ..live
            },
            State {
                b: (i32::MAX, 0),
                ..live
            },
            State {
                a: (14337, 14337),
                ..live
            },
            State {
                b: (20480, 20480),
                ..live
            },
            State {
                latch: true,
                done: true,
                ..live
            },
            State {
                b: (23552, 9216),
                latch: true,
                ..live
            },
            State {
                tick: MAX,
                b: (23552, 9216),
                done: true,
                ..live
            },
        ] {
            self.error("invalid-state", &s.request(m, 0, ID), 1)?;
        }
        let mut end = State { tick: MAX, ..SPAWN }.request(m, 0, ID);
        self.error("end", &end, 2)?;
        end[245] = 1;
        self.error("invalid-before-end", &end, 1)
    }
}

pub fn demo(worker: &Path) -> Result<()> {
    let m = fixture();
    let s = State {
        tick: 4,
        a: (42 * 256, 9216),
        b: (108 * 256, 9216),
        ..SPAWN
    };
    let q = s.request(&m, 0x12, 7);
    let slot = s.step(&m, 0x12);
    io::expect(worker, &q, 0, &reply(&q, 0, Some(slot)))?;
    let (s, [toggle, clear]) = slot;
    println!(
        "tick={} A.x={} B.x={} toggle={toggle} clear={clear}",
        s.tick,
        s.a.0 / 256,
        s.b.0 / 256
    );
    Ok(())
}

pub fn check(worker: &Path) -> Result<Value> {
    let mut p = Probe {
        worker,
        counts: BTreeMap::new(),
        id: ID,
    };
    let m = fixture();
    p.replay(&m)?;
    p.devices(&m)?;
    p.invalid(&m)?;
    let q = SPAWN.request(&m, 0x12, u64::MAX);
    let expected = reply(&q, 0, Some(SPAWN.step(&m, 0x12)));
    p.check("single", &q, 0, &expected)?;
    p.check(
        "stream",
        &[q, q].concat(),
        0,
        &[expected, expected].concat(),
    )?;
    io::open_input(worker, &q, &expected)?;
    p.counts.insert("open-stdin", 1);
    let mut rng = Cases(608);
    for key in 0..=255 {
        let mut m = std::array::from_fn(|_| u8::from(rng.below(9) == 0));
        m[34] = 0;
        m[39] = 0;
        for d in [2, 3] {
            loop {
                let i = rng.below(192) as usize;
                if !matches!(i, 34 | 39) && m[i] < 2 {
                    m[i] = d;
                    break;
                }
            }
        }
        let mut s = State {
            tick: 1 + rng.below(MAX - 1),
            a: rng.point(&m),
            b: rng.point(&m),
            latch: rng.below(2) == 1,
            done: false,
        };
        s.done = s.latch && s.on(&m, 3);
        p.tick("arbitrary", &m, s, key)?;
    }
    let count: usize = p.counts.values().sum();
    ensure!(count == 821, "Unexpected suite size {count}");
    Ok(json!({"cases":count,"comparison":p.counts,"replay":replay::check(worker)?}))
}
