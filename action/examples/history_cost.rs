//! Replay real Emberford rows and time history encoding separately from gameplay.
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{env, fs::File, hint::black_box, io::Read, time::Instant};
use taktvale_action::frontier::{Commands, Events, Game, MAX_BYTES, Mission, SAMPLE};

type Row = (u32, Commands, Events);
const DOMAIN: &[u8] = b"taktvale-frontier-input-events-1";
const PAIRS: usize = 10;

fn source() -> Result<Mission, Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let Some(path) = args.next() else {
        return Ok(Mission::read(SAMPLE.as_bytes())?);
    };
    if args.next().is_some() {
        return Err("usage: history_cost [MISSION.json]".into());
    }
    let mut bytes = vec![];
    File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(Mission::read(&bytes)?)
}

fn record(mission: &Mission) -> Result<(Game, Vec<Row>), &'static str> {
    let mut game = Game::new(mission.clone())?;
    let mut rows = Vec::new();
    while !game.finished() {
        let tick = game.state().tick;
        let inputs = game.scripted();
        rows.push((tick, inputs, game.step(inputs)?));
    }
    Ok((game, rows))
}

fn encode<const REUSE: bool>(rows: &[Row], expected: &str) -> u128 {
    let start = Instant::now();
    let mut hash = Sha256::new_with_prefix(DOMAIN);
    let mut scratch = Vec::with_capacity(if REUSE { 512 } else { 0 });
    for row in black_box(rows) {
        if REUSE {
            scratch.clear();
            serde_json::to_writer(&mut scratch, row).unwrap();
            hash.update(&scratch);
        } else {
            hash.update(serde_json::to_vec(row).unwrap());
        }
    }
    drop(scratch);
    let digest = black_box(hash.finalize());
    let ns = start.elapsed().as_nanos();
    assert_eq!(format!("{digest:x}"), expected);
    ns
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mission = source()?;
    let (game, rows) = record(&mission)?;
    let trace = game.trace();
    let mut scratch = Vec::with_capacity(512);
    let mut bytes = 0;
    let mut max = 0;
    let mut growth_rows = 0;
    for row in &rows {
        let previous = scratch.capacity();
        scratch.clear();
        serde_json::to_writer(&mut scratch, row)?;
        assert_eq!(scratch, serde_json::to_vec(row)?);
        bytes += scratch.len();
        max = max.max(scratch.len());
        growth_rows += usize::from(scratch.capacity() != previous);
    }

    encode::<false>(&rows, &trace);
    encode::<true>(&rows, &trace);
    let mut samples = vec![];
    for i in 0..PAIRS {
        let fresh = || encode::<false>(&rows, &trace);
        let reuse = || encode::<true>(&rows, &trace);
        let (fresh_ns, reuse_ns) = if i % 2 == 0 {
            (fresh(), reuse())
        } else {
            let second = reuse();
            (fresh(), second)
        };
        let mut replay = Game::new(mission.clone())?;
        let start = Instant::now();
        for (_, inputs, _) in &rows {
            black_box(replay.step(*inputs)?);
        }
        let step_ns = start.elapsed().as_nanos();
        assert_eq!(replay.trace(), trace);
        assert_eq!(replay.digest(), game.digest());
        samples.push(json!({
            "fresh_first": i % 2 == 0, "fresh_ns": fresh_ns,
            "reuse_ns": reuse_ns, "step_ns": step_ns
        }));
    }
    println!(
        "{}",
        json!({
            "format": 1, "rules": mission.rules, "ticks": rows.len(), "trace": trace,
            "state": game.digest(), "row_bytes": bytes, "max_row_bytes": max,
            "scratch_growth_rows": growth_rows, "scratch_capacity": scratch.capacity(),
            "samples": samples
        })
    );
    Ok(())
}
