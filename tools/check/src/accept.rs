//! Acceptance runs are opt-in, on an otherwise idle host with a pinned worker.
use crate::{hash, movement::Cases};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use taktvale_room::{
    BODY, Board, Client, Pipe, SPAWN, State, TILE, expected, fixture, legal, reference, request,
};

struct Oracle {
    pipe: Pipe,
    id: u64,
    inputs: Sha256,
    replies: Sha256,
}

impl Oracle {
    fn compare(&mut self, m: &Board, s: State, keys: &[u8]) -> Result<State> {
        self.id += 1;
        let q = request(m, s, keys, self.id);
        let trace = reference(m, s, keys);
        let actual = self
            .pipe
            .exchange(&q, Instant::now() + Duration::from_secs(5))?;
        ensure!(
            actual == expected(&q, &trace),
            "Mismatch at request {} for {s:?}, keys {keys:?}",
            self.id
        );
        self.inputs.update(q);
        self.replies.update(actual);
        Ok(trace.last().unwrap().0)
    }
}

fn corpus(worker: &Path) -> Result<Value> {
    let mut oracle = Oracle {
        pipe: Pipe::start(worker)?,
        id: 0,
        inputs: Sha256::new(),
        replies: Sha256::new(),
    };
    let seed = 0x54_41_4b_54;
    let mut rng = Cases(seed);
    let board = fixture();
    // Restart at the initial state on a fixed schedule to avoid long frozen runs.
    for _ in 0..500 {
        let mut s = SPAWN;
        for _ in 0..10 {
            let keys: [u8; 10] = std::array::from_fn(|_| rng.below(256) as u8);
            s = oracle.compare(&board, s, &keys)?;
        }
    }
    for _ in 0..50_000 {
        let mut m = std::array::from_fn(|_| u8::from(rng.below(5) == 0));
        m[34] = 0;
        m[39] = 0;
        for tag in [2, 3] {
            loop {
                let i = rng.below(192) as usize;
                if i != 34 && i != 39 && m[i] < 2 {
                    m[i] = tag;
                    break;
                }
            }
        }
        let mut s = State {
            tick: rng.below(u32::MAX - 1) + 1,
            a: rng.point(&m),
            b: rng.point(&m),
            latch: rng.below(2) == 1,
            done: false,
        };
        s.done = s.latch && s.on(&m, 3);
        oracle.compare(&m, s, &[rng.below(256) as u8])?;
    }
    let offsets = [-513, -512, -511, -1, 0, 1, 511, 512, 513];
    let mut patterns = [0u32; 16];
    for (mask, total) in patterns.iter_mut().enumerate() {
        let mut m = board;
        for (k, index) in [87, 88, 103, 104].into_iter().enumerate() {
            m[index] = ((mask >> k) & 1) as u8;
        }
        for anchor_x in [7, 8, 9]
            .into_iter()
            .flat_map(|i| [i * TILE, i * TILE - BODY])
        {
            for anchor_y in [5, 6, 7]
                .into_iter()
                .flat_map(|i| [i * TILE, i * TILE - BODY])
            {
                for dx in offsets {
                    for dy in offsets {
                        let a = (anchor_x + dx, anchor_y + dy);
                        if !legal(&m, a) {
                            continue;
                        }
                        for k in 0..16 {
                            let s = State {
                                tick: 1,
                                a,
                                b: a,
                                ..SPAWN
                            };
                            oracle.compare(&m, s, &[k * 17])?;
                            *total += 1;
                        }
                    }
                }
            }
        }
    }
    for x in [0, 16 * TILE - BODY] {
        for y in [0, 12 * TILE - BODY] {
            for k in 0..16 {
                oracle.compare(
                    &board,
                    State {
                        tick: 1,
                        a: (x, y),
                        ..SPAWN
                    },
                    &[k],
                )?;
            }
        }
    }
    Ok(
        json!({"seed":seed,"trajectory_ticks":50000,"arbitrary_ticks":50000,"per_wall_mask":patterns,"corners":64,"requests":oracle.id,
        "inputs_sha256":format!("{:x}",oracle.inputs.finalize()),"replies_sha256":format!("{:x}",oracle.replies.finalize())}),
    )
}

fn us(t: Instant) -> u64 {
    t.elapsed().as_nanos().div_ceil(1000) as u64
}
fn process_stat(path: &str, key: &str) -> Result<u64> {
    let text = fs::read_to_string(path)?;
    text.lines()
        .find_map(|s| s.strip_prefix(key))
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .context("Linux process counters unavailable")
}
fn delayed_ns() -> Result<u64> {
    Ok(fs::read_to_string("/proc/self/schedstat")?
        .split_whitespace()
        .nth(1)
        .context("No scheduler statistics")?
        .parse()?)
}

fn latency(worker: &Path) -> Result<Value> {
    let start = Instant::now();
    let mut client = Client::new(worker, fixture(), SPAWN);
    client.append(&[0])?;
    client.confirm()?;
    let cold = us(start);
    client.terminate()?;
    let start = Instant::now();
    client.append(&[0])?;
    client.confirm()?;
    let recovery = us(start);
    let mut trials = Vec::new();
    let mut passed = true;
    for correction in [false, true] {
        // Move in a loop away from the devices. Keep both axes active on both bodies.
        let keys = [0x99, 0x55, 0x66, 0xaa];
        if correction {
            client.append(&keys.repeat(3))?;
        }
        for trial in 1..=3 {
            let mut samples = Vec::with_capacity(10_000);
            let delay = delayed_ns()?;
            for i in 0..10_512 {
                let start = Instant::now();
                if correction {
                    client.edit(client.history.first(), keys[(i + 1) % 4])?;
                } else {
                    client.append(&[keys[i % 4]])?;
                    client.confirm()?;
                }
                if i >= 512 {
                    samples.push(us(start));
                }
            }
            let wait = delayed_ns()?.saturating_sub(delay);
            ensure!(!client.history.state().done, "Frozen benchmark");
            samples.sort_unstable();
            let limit = if correction { 8000 } else { 2000 };
            passed &= samples[9899] <= limit;
            trials.push(json!({"workload":if correction{"correct_12"}else{"advance_1"},"trial":trial,
             "p50_us":samples[4999],"p95_us":samples[9499],"p99_us":samples[9899],"p999_us":samples[9989],"max_us":samples[9999],
             "over_target":samples.iter().filter(|&&n|n>limit).count(),"host_run_queue_ns_including_warmup":wait}));
        }
    }
    Ok(
        json!({"passed":passed,"cold_us":cold,"recovery_us":recovery,"warmup":512,"samples":10000,"trials":trials,
        "wire_bytes_per_exchange":646,"host_peak_kib":process_stat("/proc/self/status","VmHWM:")?,
        "worker_peak_kib":process_stat(&format!("/proc/{}/status",client.pid().context("Missing worker")?),"VmHWM:")?}),
    )
}

pub fn run(worker: &Path) -> Result<()> {
    let sha = hash(worker)?;
    let started = Instant::now();
    let tests = corpus(worker)?;
    let elapsed = started.elapsed().as_secs_f64();
    let timing = latency(worker)?;
    ensure!(hash(worker)? == sha, "Worker changed");
    let cpu = fs::read_to_string("/proc/cpuinfo")?;
    let name = cpu
        .lines()
        .find(|s| s.starts_with("model name"))
        .and_then(|s| s.split_once(':'))
        .context("CPU model unavailable")?
        .1
        .trim();
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"worker_sha256":sha,"runner_sha256":hash(&std::env::current_exe()?)?,
    "cpu":name,"kernel":fs::read_to_string("/proc/sys/kernel/osrelease")?.trim(),"corpus":tests,"corpus_seconds":elapsed,"latency":timing})
        )?
    );
    ensure!(timing["passed"] == true, "Latency target missed");
    Ok(())
}
