//! Check restart timings with files just written on a local drive.
//! Run these deterministic cases with a new directory on each invocation.
use serde_json::{Value, json};
use std::{env, fs, path::Path, time::Instant};
use taktvale_action::wilds::{
    Leg, Path as Route, Plan, RADIUS, SIDE, World,
    sleep::{Operation, run},
};

const TURN: u32 = 1800;
const DENSITY: u8 = 10;

fn course(n: u8) -> Plan {
    let paths = (0..n)
        .map(|slot| {
            let i = i32::from(slot);
            let start = [
                (i % 8 * 16 - 56) * SIDE + SIDE / 2,
                (i / 8 * 16 - 24) * SIDE + SIDE / 2,
            ];
            let legs = [[512, 512], [-512, -512]]
                .map(|step| Leg { ticks: TURN, step })
                .to_vec();
            Route { slot, start, legs }
        })
        .collect();
    Plan {
        version: 1,
        seed: 143,
        radius: RADIUS,
        herd: DENSITY,
        ticks: TURN * 2,
        paths,
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn measure(dir: &Path, n: u8) -> Result<Value> {
    let plan = course(n);
    plan.budget(plan.ticks)?;
    let start = Instant::now();
    let mut oracle = World::new(plan.clone())?;
    oracle.advance_to(TURN)?;
    let midpoint = oracle.digest();
    let replay_us = start.elapsed().as_micros();
    oracle.advance_to(plan.ticks)?;
    let digest = oracle.digest();
    let schedule = oracle.schedule();
    let counts = json!(oracle.counts());
    drop(oracle);
    let start = Instant::now();
    let first = run(plan.clone(), dir, Operation::Save(TURN))?;
    let save_us = start.elapsed().as_micros();
    let start = Instant::now();
    let loaded = run(plan.clone(), dir, Operation::Inspect)?;
    let restore_us = start.elapsed().as_micros();
    assert_eq!(first["state"]["digest"], midpoint);
    assert_eq!(first["tip"], loaded["tip"]);
    let tip = loaded["tip"].as_str().unwrap();
    let start = Instant::now();
    let travel = run(
        plan,
        dir,
        Operation::Advance {
            tip,
            stop: TURN * 2,
        },
    )?;
    let continue_us = start.elapsed().as_micros();
    assert_eq!(travel["state"]["counts"], counts);
    assert_eq!(travel["state"]["schedule"], schedule);
    assert_eq!(travel["state"]["digest"], digest);
    assert_eq!(travel["traffic"]["wakes_from_save"], first["sleeping"]);
    Ok(json!({
        "travellers":n,"turn":TURN,"herd":DENSITY,"replay_us":replay_us,"save_us":save_us,
        "inspect_us":restore_us,"restart_and_finish_us":continue_us,"active":first["active"],
        "sleeping":first["sleeping"],"rows":first["bodies"],"pack_bytes":first["pages"]["bytes"],
        "wakes":travel["traffic"]["wakes_from_save"],"read_on_wake":travel["traffic"]["wake_bytes_read"],
        "schedule":schedule,"digest":digest
    }))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [dir] = args.as_slice() else {
        return Err("Expected NEW_DIRECTORY".into());
    };
    let root = Path::new(dir);
    fs::create_dir(root)?;
    for n in [4, 8, 16, 32] {
        println!("{}", measure(&root.join(n.to_string()), n)?);
    }
    Ok(())
}
