use super::*;
use crate::movement::legal;
use std::{
    fs::File,
    io::Read,
    time::{Duration, Instant},
};
use taktvale_history::{Error, History, Ticket, WINDOW};

type Timeline = History<State, u8, [u8; 2]>;
const LIMIT: usize = 1 << 20;

fn decode(raw: &[u8]) -> State {
    let word = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    State {
        tick: word(0),
        a: (word(4) as i32, word(8) as i32),
        b: (word(12) as i32, word(16) as i32),
        latch: raw[20] == 1,
        done: raw[21] == 1,
    }
}

struct Log {
    map: Board,
    initial: State,
    inputs: Vec<u8>,
}

impl Log {
    fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(
            (223..=LIMIT).contains(&bytes.len()) && &bytes[..5] == b"RD2L\x01",
            "Unsupported or truncated replay"
        );
        let map: Board = bytes[5..197].try_into()?;
        let raw = &bytes[197..219];
        let initial = decode(raw);
        let count = u32::from_le_bytes(bytes[219..223].try_into()?);
        ensure!(
            count as usize == bytes.len() - 223 && initial.tick.checked_add(count).is_some(),
            "Invalid replay length"
        );
        ensure!(
            map[34] == 0
                && map[39] == 0
                && map.iter().all(|&x| x <= 3)
                && [2, 3]
                    .iter()
                    .all(|d| map.iter().filter(|x| *x == d).count() == 1),
            "Invalid terrain"
        );
        ensure!(
            raw == initial.encode()
                && legal(&map, initial.a)
                && legal(&map, initial.b)
                && (initial.tick != 0 || initial == SPAWN)
                && initial.done == (initial.latch && initial.on(&map, 3)),
            "Invalid snapshot"
        );
        Ok(Self {
            map,
            initial,
            inputs: bytes[223..].to_vec(),
        })
    }
}

fn request(m: &Board, s: State, keys: &[u8], id: u64) -> [u8; 246] {
    assert!((1..=16).contains(&keys.len()));
    let mut q = s.request(m, keys[0], id);
    q[7] = keys.len() as u8;
    q[230..230 + keys.len()].copy_from_slice(keys);
    q
}

fn reference(m: &Board, mut s: State, keys: &[u8]) -> Vec<Slot> {
    keys.iter()
        .map(|&k| {
            let v = s.step(m, k);
            s = v.0;
            v
        })
        .collect()
}

fn expected(q: &[u8; 246], slots: &[Slot]) -> [u8; 400] {
    let mut r = reply(q, 0, None);
    r[7] = slots.len() as u8;
    for (out, (s, e)) in r[16..].as_chunks_mut::<24>().0.iter_mut().zip(slots) {
        out[..22].copy_from_slice(&s.encode());
        out[22..].copy_from_slice(e);
    }
    r
}

fn validate(q: &[u8; 246], r: &[u8; 400], trace: &[Slot]) -> Result<Vec<Slot>, Error> {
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

struct Client<'a> {
    worker: &'a Path,
    pipe: Option<io::Pipe>,
    map: Board,
    history: Timeline,
}

impl<'a> Client<'a> {
    fn new(worker: &'a Path, map: Board, s: State) -> Self {
        Self {
            worker,
            pipe: None,
            map,
            history: Timeline::new(s.tick, s),
        }
    }

    fn send(&mut self, mut t: Ticket) -> Result<(), Error> {
        loop {
            let (s, keys) = self.history.request(t)?;
            let q = request(&self.map, s, keys, t.id);
            let trace = reference(&self.map, s, keys);
            let deadline = Instant::now()
                + Duration::from_millis(if self.pipe.is_none() { 5000 } else { 250 });
            let result = (|| -> Result<_> {
                if self.pipe.is_none() {
                    self.pipe = Some(io::Pipe::start(self.worker)?);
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
    fn append(&mut self, keys: &[u8]) -> Result<()> {
        let ticket = self.history.append(keys).map_err(problem)?;
        self.send(ticket).map_err(problem)
    }
    fn edit(&mut self, tick: u32, value: u8) -> Result<()> {
        let ticket = self.history.edit(tick, value).map_err(problem)?;
        self.send(ticket).map_err(problem)
    }
}

fn problem(e: Error) -> anyhow::Error {
    anyhow::anyhow!("History: {e:?}")
}

pub fn play(worker: &Path, path: &Path, changes: &[String]) -> Result<()> {
    let log = if path == Path::new("--fixture") {
        let mut inputs = vec![0; WINDOW];
        inputs[..5].fill(0x12);
        Log {
            map: fixture(),
            initial: SPAWN,
            inputs,
        }
    } else {
        let mut bytes = Vec::new();
        File::open(path)?
            .take((LIMIT + 1) as u64)
            .read_to_end(&mut bytes)?;
        Log::parse(&bytes)?
    };
    // Keep the last full editing window even when the final chunk would be shorter.
    let boundary = log.inputs.len().saturating_sub(WINDOW);
    let first = log.initial.tick + boundary as u32;
    let end = log.initial.tick + log.inputs.len() as u32;
    let edits = changes
        .iter()
        .map(|arg| -> Result<_> {
            let (tick, hex) = arg.split_once('=').context("Expected TICK=HEX")?;
            let tick: u32 = tick.parse()?;
            ensure!(
                (first..end).contains(&tick)
                    && hex.len() == 2
                    && hex.bytes().all(|x| x.is_ascii_hexdigit()),
                "Invalid edit {arg} in [{first},{end})"
            );
            Ok((tick, u8::from_str_radix(hex, 16)?))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut client = Client::new(worker, log.map, log.initial);
    for keys in log.inputs[..boundary].chunks(WINDOW) {
        client.append(keys)?;
        publish(&mut client)?;
    }
    if boundary < log.inputs.len() {
        client.append(&log.inputs[boundary..])?;
        for (tick, key) in edits {
            client.edit(tick, key)?;
        }
        publish(&mut client)?;
    }
    println!("final={:?}", client.history.state());
    Ok(())
}

fn publish(client: &mut Client<'_>) -> Result<()> {
    for (tick, events) in client
        .history
        .confirm(client.history.cursor())
        .map_err(problem)?
    {
        if events != [0, 0] {
            println!("tick={tick} toggle={} clear={}", events[0], events[1]);
        }
    }
    Ok(())
}

fn compare(client: &Client<'_>, initial: State, keys: &[u8]) -> Result<()> {
    let trace = reference(&client.map, initial, keys);
    ensure!(
        client.history.first() == initial.tick && client.history.entries().len() == keys.len(),
        "History boundaries"
    );
    for ((e, k), slot) in client.history.entries().iter().zip(keys).zip(trace) {
        ensure!(
            e.input == *k && (e.state, e.events) == slot,
            "Incorrect replay at {}",
            e.state.tick
        );
    }
    Ok(())
}

pub fn check(worker: &Path) -> Result<Value> {
    let started = Instant::now();
    let map = fixture();
    let mut pipe = io::Pipe::start(worker)?;
    let mut exchanges = 0;
    let mut run = |q: &[u8; 246], want: [u8; 400]| -> Result<[u8; 400]> {
        let reply = pipe.exchange(
            q,
            Instant::now() + Duration::from_millis(if exchanges == 0 { 5000 } else { 250 }),
        )?;
        exchanges += 1;
        ensure!(reply == want, "Batch mismatch at exchange {exchanges}");
        Ok(reply)
    };
    let keys = [
        0x12, 0x12, 0x12, 0x12, 0x12, 0x03, 0x30, 0xff, 1, 2, 4, 8, 16, 32, 64, 128,
    ];
    let mut id = 0u64;
    let mut splits = 0;
    for n in 1..=16 {
        for left in 0..=16 {
            let s = State {
                tick: MAX - left,
                ..SPAWN
            };
            id += 1;
            let q = request(&map, s, &keys[..n], id);
            run(
                &q,
                if left < n as u32 {
                    reply(&q, 2, None)
                } else {
                    expected(&q, &reference(&map, s, &keys[..n]))
                },
            )?;
            if n < 16 {
                let mut bad = q;
                bad[230 + n] = 1;
                run(&bad, reply(&bad, 1, None))?;
            }
        }
        for cut in 0..=n {
            let mut s = SPAWN;
            let mut joined = Vec::new();
            for part in [&keys[..cut], &keys[cut..n]] {
                if part.is_empty() {
                    continue;
                }
                id += 1;
                let q = request(&map, s, part, id);
                let r = run(&q, expected(&q, &reference(&map, s, part)))?;
                let end = 16 + part.len() * 24;
                joined.extend_from_slice(&r[16..end]);
                s = decode(&r[end - 24..end]);
            }
            id += 1;
            let q = request(&map, SPAWN, &keys[..n], id);
            let whole = run(&q, expected(&q, &reference(&map, SPAWN, &keys[..n])))?;
            ensure!(joined == whole[16..16 + 24 * n], "Split {cut}/{n}");
            splits += 1;
        }
    }
    let q = request(&map, SPAWN, &keys, 1);
    let full = expected(&q, &reference(&map, SPAWN, &keys));
    io::expect(worker, &q, 0, &full)?;
    run(&q, full)?;
    for cut in 1..246 {
        io::expect(worker, &[&q[..], &q[..cut]].concat(), 1, &full)?;
    }
    let mut client = Client::new(worker, map, SPAWN);
    let mut inputs = [0u8; WINDOW];
    inputs[..5].fill(0x12);
    client.append(&inputs)?;
    compare(&client, SPAWN, &inputs)?;
    for tick in [3, 4] {
        inputs[tick] = 0x10;
        client.edit(tick as u32, 0x10)?;
        compare(&client, SPAWN, &inputs)?;
    }
    ensure!(
        !client.history.state().done && !client.history.state().latch,
        "Stale device state"
    );
    for tick in (0..WINDOW).rev() {
        for key in [0x03, 0x21] {
            inputs[tick] = key;
            client.edit(tick as u32, key)?;
            compare(&client, SPAWN, &inputs)?;
        }
    }
    client.pipe.as_mut().unwrap().terminate()?;
    client.edit(0, 0x12)?;
    inputs[0] = 0x12;
    compare(&client, SPAWN, &inputs)?;
    let t = client.history.append(&[0]);
    ensure!(t == Err(Error::Range), "Exceeded the provisional window");
    let released = client.history.confirm(12).map_err(problem)?;
    ensure!(
        released.len() == 12 && client.history.confirm(12).map_err(problem)?.is_empty(),
        "Duplicate confirmation"
    );
    let missing = worker.join("not-a-program");
    let mut paused = Client::new(&missing, map, SPAWN);
    let ticket = paused.history.append(&inputs).map_err(problem)?;
    ensure!(
        paused.send(ticket) == Err(Error::Paused) && paused.history.state() == SPAWN,
        "Lost proposal on retry"
    );
    paused.worker = worker;
    let ticket = paused.history.resume().map_err(problem)?;
    paused.send(ticket).map_err(problem)?;
    compare(&paused, SPAWN, &inputs)?;
    let mut at_end = Client::new(
        worker,
        map,
        State {
            tick: MAX - 12,
            ..SPAWN
        },
    );
    at_end.append(&inputs)?;
    at_end.edit(MAX - 1, 0)?;
    ensure!(at_end.history.cursor() == MAX, "End cursor");
    at_end.history.confirm(MAX).map_err(problem)?;
    ensure!(
        at_end.history.append(&[0]) == Err(Error::Range),
        "Tick wrapped"
    );
    Ok(
        json!({"split_points":splits,"budget_cases":16*17,"persistent_exchanges":exchanges,
    "partial_second_requests":245,"edit_depths":WINDOW,"elapsed_s":started.elapsed().as_secs_f64()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_replies_and_partial_confirmation() {
        let mut h = History::<u32, u8, u8>::new(MAX - 3, 10);
        let t = h.append(&[1, 2, 3]).unwrap();
        assert_eq!(h.append(&[9]), Err(Error::Busy));
        assert_eq!(h.edit(MAX - 3, 2), Err(Error::Busy));
        assert_eq!(h.confirm(MAX - 3), Err(Error::Busy));
        assert_eq!(h.commit(t, vec![(11, 1)]), Err(Error::Range));
        assert_eq!(h.state(), 10);
        let retry = h.failed(t).unwrap();
        assert_ne!(t.id, retry.id);
        assert_ne!(t.generation, retry.generation);
        assert_eq!(t.revision, retry.revision);
        let trace = vec![(11, 1), (13, 2), (16, 3)];
        for stale in [
            t,
            Ticket {
                revision: 0,
                ..retry
            },
            Ticket {
                generation: 0,
                ..retry
            },
        ] {
            assert_eq!(h.commit(stale, trace.clone()), Err(Error::Stale));
        }
        assert_eq!(h.failed(retry), Err(Error::Paused));
        assert_eq!(h.request(retry), Err(Error::Paused));
        let t = h.resume().unwrap();
        assert_eq!(h.request(t).unwrap(), (10, &[1u8, 2, 3][..]));
        h.commit(t, trace.clone()).unwrap();
        assert_eq!(h.commit(t, trace), Err(Error::Stale));
        assert_eq!(h.confirm(MAX - 1).unwrap(), [(MAX - 3, 1), (MAX - 2, 2)]);
        assert_eq!(h.edit(MAX - 2, 0), Err(Error::Range));
        let t = h.edit(MAX - 1, 9).unwrap();
        assert_eq!(h.request(t).unwrap(), (13, &[9u8][..]));
        let t = h.failed(t).unwrap();
        assert_eq!(h.failed(t), Err(Error::Paused));
        h.discard().unwrap();
        assert_eq!(h.state(), 16);
        let t = h.edit(MAX - 1, 9).unwrap();
        h.commit(t, vec![(22, 9)]).unwrap();
        assert_eq!(h.confirm(MAX).unwrap(), [(MAX - 1, 9)]);
        assert_eq!(h.state(), 22);
        assert_eq!(h.confirm(MAX).unwrap(), []);
        assert_eq!(h.append(&[0]), Err(Error::Range));
    }

    #[test]
    fn counter_replaces_every_suffix() {
        let mut h = History::<u32, u8, u32>::new(7, 0);
        assert_eq!(h.append(&[]), Err(Error::Range));
        assert_eq!(h.append(&[1; 13]), Err(Error::Range));
        let mut keys = [1u8; WINDOW];
        let t = h.append(&keys).unwrap();
        h.commit(t, (1..=12).map(|x| (x, x % 3)).collect()).unwrap();
        for i in (0..WINDOW).rev().chain(0..WINDOW) {
            keys[i] += 1;
            let t = h.edit(7 + i as u32, keys[i]).unwrap();
            let (mut x, suffix) = h.request(t).unwrap();
            assert_eq!(suffix, &keys[i..]);
            let trace = suffix
                .iter()
                .map(|&k| {
                    x += u32::from(k);
                    (x, x % 3)
                })
                .collect();
            h.commit(t, trace).unwrap();
            let mut fresh = 0;
            for (e, k) in h.entries().iter().zip(keys) {
                fresh += u32::from(k);
                assert_eq!((e.input, e.state, e.events), (k, fresh, fresh % 3));
            }
        }
    }

    #[test]
    fn reject_corrupt_replies() {
        let q = request(&fixture(), SPAWN, &[0x12, 3], 7);
        let trace = reference(&fixture(), SPAWN, &[0x12, 3]);
        let good = expected(&q, &trace);
        for i in 0..400 {
            let mut bad = good;
            bad[i] ^= 1;
            assert_eq!(validate(&q, &bad, &trace), Err(Error::Stale));
        }
        for status in [1, 2] {
            assert_eq!(
                validate(&q, &reply(&q, status, None), &trace),
                Err(Error::Rejected)
            );
        }
    }

    #[test]
    fn bounded_replay_log() {
        let mut bytes = [
            &b"RD2L\x01"[..],
            &fixture(),
            &SPAWN.encode(),
            &[2, 0, 0, 0, 3, 0x30],
        ]
        .concat();
        assert_eq!(Log::parse(&bytes).unwrap().inputs, [3, 0x30]);
        for i in 0..bytes.len() {
            assert!(Log::parse(&bytes[..i]).is_err());
        }
        for (i, x) in [
            (4, 2),
            (5, 4),
            (39, 1),
            (40, 0),
            (217, 2),
            (218, 1),
            (219, 1),
        ] {
            let mut bad = bytes.clone();
            bad[i] = x;
            assert!(Log::parse(&bad).is_err());
        }
        bytes[197..201].copy_from_slice(&(MAX - 1).to_le_bytes());
        assert!(Log::parse(&bytes).is_err());
        bytes.resize(LIMIT + 1, 0);
        assert!(Log::parse(&bytes).is_err());
    }
}
