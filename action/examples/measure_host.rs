//! Local synchronous host timing with a fixed burst of duplicate inputs.
use serde_json::json;
use std::{env, path::Path, time::Instant};
use taktvale_action::{
    Action, Arena, Command, Id, Side,
    session::{Delivery, Operation, Receipt},
    world::World,
};

const STEPS: u32 = 2048;

fn run(path: &Path, ring: bool) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let mut oracle = Arena::default();
    for i in 0..4 {
        oracle.spawn(i, Side::Player, 4 + i, 4, 255).unwrap();
    }
    let mut world = if ring {
        World::create_ring(path, oracle)?
    } else {
        World::create(path, oracle)?
    };
    let mut times = Vec::with_capacity(STEPS as usize);
    let mut limited = 0;
    let mut duplicates = 0;
    let mut accepted = 0;
    for target in 0..STEPS {
        let action = if target.is_multiple_of(2) {
            Action::Right
        } else {
            Action::Left
        };
        let now = Instant::now();
        for slot in 0..4 {
            let delivery = Delivery {
                actor: Id(slot, 1),
                connection: 1,
                session: 1,
                operation: Operation::Input { target, action },
            };
            for attempt in 0..16 {
                match (attempt, world.deliver(delivery)?) {
                    (0, Receipt::Queued) => (),
                    (1..=3, Receipt::Duplicate) => duplicates += 1,
                    (4.., Receipt::RateLimited) => limited += 1,
                    _ => return Err(format!("Unexpected admission at tick {target}").into()),
                }
            }
        }
        let frame = world.advance()?.0;
        times.push(now.elapsed().as_nanos());
        accepted += frame.commands.len();
        let commands: Vec<_> = (0..4)
            .map(|i| Command {
                actor: Id(i, 1),
                action,
            })
            .collect();
        if frame != oracle.step(&commands).map_err(|_| "Offline step failed")? {
            return Err(format!("Replay mismatch at tick {target}").into());
        }
    }
    drop(world);
    if World::resume(path, false)?.snapshot()? != oracle.save() {
        return Err("Restart mismatch".into());
    }
    times.sort_unstable();
    let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    Ok(
        json!({"layout":if ring{"ring"}else{"files"},"ticks":times.len(),"accepted":accepted,"duplicates":duplicates,"limited":limited,
        "p50_ns":percentile(50),"p95_ns":percentile(95),"p99_ns":percentile(99),"max_ns":percentile(100),
        "over_budget":times.iter().filter(|&&ns|ns*60>1_000_000_000).count()}),
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [parent] = args.as_slice() else {
        return Err("Expected a new measurement directory".into());
    };
    let root = Path::new(parent);
    std::fs::create_dir(root)?;
    let files = run(&root.join("files"), false)?;
    let ring = run(&root.join("ring"), true)?;
    println!("{}", json!({"version":1,"trials":[files,ring]}));
    Ok(())
}
