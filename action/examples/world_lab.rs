//! A local two-player checkpoint exercise. The caller owns this directory.
use serde_json::json;
use std::{env, path::Path};
use taktvale_action::{
    Action, Arena, Id, Side,
    session::{Delivery, Operation, Receipt},
    world::World,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [mode, path, ticks] = args.as_slice() else {
        return Err("Expected create|create-ring|resume|recover DIRECTORY TICKS".into());
    };
    let count: u32 = ticks.to_str().ok_or("Expected ticks")?.parse()?;
    if count > 256 {
        return Err("At most 256 steps per request".into());
    }
    let dir = Path::new(path);
    let mut world = match mode.to_str() {
        Some("create" | "create-ring") => {
            let mut a = Arena::default();
            a.spawn(0, Side::Player, 3, 4, 255).unwrap();
            a.spawn(1, Side::Player, 5, 4, 255).unwrap();
            a.spawn(2, Side::Enemy, 4, 4, 255).unwrap();
            if mode == "create-ring" {
                World::create_ring(dir, a)?
            } else {
                World::create(dir, a)?
            }
        }
        Some("resume") => World::resume(dir, false)?,
        Some("recover") => World::resume(dir, true)?,
        _ => return Err("Unknown host operation".into()),
    };
    let mut replay = Arena::load(&world.snapshot()?).map_err(|_| "Invalid snapshot")?;
    let start = replay.tick();
    let mut events = Vec::new();
    for _ in 0..count {
        let tick = replay.tick();
        for slot in 0..2 {
            let actor = Id(slot, 1);
            if replay.hp(actor).is_none() {
                continue;
            }
            let action = if tick % 12 == u32::from(slot) {
                Action::Dodge
            } else {
                Action::Attack
            };
            let receipt = world.deliver(Delivery {
                session: world.generation(),
                actor,
                connection: 1,
                operation: Operation::Input {
                    target: tick,
                    action,
                },
            })?;
            if receipt != Receipt::Queued {
                return Err("Admission failed".into());
            }
        }
        let (frame, _) = world.advance()?;
        let inputs: Vec<_> = frame
            .commands
            .iter()
            .copied()
            .filter(|c| c.actor.0 < 2)
            .collect();
        if replay.step(&inputs).map_err(|_| "Invalid offline step")? != frame {
            return Err("Replay mismatch".into());
        }
        events.push(frame.events);
    }
    let state = world.snapshot()?;
    println!(
        "{}",
        json!({"api":1,"generation":world.generation(),"damaged":world.damaged_on_open(),"start":start,"end":replay.tick(),"state":state.as_slice(),"events":events})
    );
    Ok(())
}
