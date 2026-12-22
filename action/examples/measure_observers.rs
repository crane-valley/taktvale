//! Exercise real loopback sockets and a saved world with a fresh directory.
//! The timer includes all participants, checkpoint I/O and thread startup.
use serde_json::{Value, json};
use std::{env, fs, io, path::Path, sync::mpsc, thread, time::Instant};
use taktvale_action::wilds::{
    Leg, Path as Route, Plan, RADIUS, SIDE, World,
    network::{self, Broadcast, Follow},
    sleep::{Operation, run},
};

fn course(n: u8) -> Plan {
    let paths = (0..n)
        .map(|slot| {
            let i = i32::from(slot);
            let start = [
                (i % 8 * 16 - 56) * SIDE - 512,
                (i / 8 * 16 - 24) * SIDE + SIDE / 2,
            ];
            let legs = vec![
                Leg {
                    ticks: 60,
                    step: [512, 0],
                },
                Leg {
                    ticks: 61,
                    step: [-512, 0],
                },
            ];
            Route { slot, start, legs }
        })
        .collect();
    Plan {
        version: 1,
        seed: 143,
        radius: RADIUS,
        herd: 10,
        ticks: 121,
        paths,
    }
}

fn play(plan: &Plan, dir: &Path, tip: &str, slots: &[u8]) -> io::Result<(Value, Vec<Value>)> {
    let (tx, rx) = mpsc::channel();
    thread::scope(|threads| {
        let host = threads.spawn(move || {
            network::broadcast(
                plan.clone(),
                Broadcast {
                    tip,
                    stop: plan.ticks,
                    directory: dir,
                    port: 0,
                    slots,
                },
                |port, _| {
                    tx.send(port).unwrap();
                    Ok(())
                },
            )
        });
        let Ok(port) = rx.recv() else {
            return Err(host.join().unwrap().unwrap_err());
        };
        let guests: Vec<_> = slots
            .iter()
            .map(|&slot| {
                threads.spawn(move || {
                    network::follow(
                        plan.clone(),
                        Follow {
                            port,
                            slot,
                            tip,
                            forget_after: slot.is_multiple_of(4).then_some(6),
                            track: Some(u64::from(slot) + 1),
                        },
                    )
                })
            })
            .collect();
        let result = host.join().unwrap()?;
        let reports = guests
            .into_iter()
            .map(|g| g.join().unwrap())
            .collect::<io::Result<Vec<_>>>()?;
        Ok((result, reports))
    })
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn measure(dir: &Path, n: u8) -> Result<Value> {
    let plan = course(n);
    let first = run(plan.clone(), dir, Operation::Save(0))?;
    let tip = first["tip"].as_str().unwrap();
    let slots: Vec<_> = (0..n).collect();
    let start = Instant::now();
    let (host, guests) = play(&plan, dir, tip, &slots)?;
    let elapsed_us = start.elapsed().as_micros();
    let mut model = World::new(plan.clone())?;
    model.advance_to(plan.ticks)?;
    assert_eq!(host["state"]["digest"], model.digest());
    let checked = run(plan, dir, Operation::Check)?;
    assert_eq!(host["tip"], checked["tip"]);
    assert_eq!(host["state"], checked["state"]);
    let mut totals = json!({});
    for (&slot, guest) in slots.iter().zip(&guests) {
        let sent = &host["observers"][usize::from(slot)];
        assert_eq!(sent["slot"], slot);
        assert_eq!(sent["commit_sent"], true);
        assert_eq!(sent["history_sha256"], guest["history_sha256"]);
        assert_eq!(host["tip"], guest["tip"]);
        let traffic = &guest["traffic"];
        assert_eq!(sent["traffic"], *traffic);
        assert_eq!(traffic["confirmed"], 22);
        assert_eq!(traffic["requests"], u64::from(slot.is_multiple_of(4)));
        assert_eq!(guest["samples"][21]["visible"]["kind"], "traveller");
        for (key, counter) in traffic.as_object().unwrap() {
            totals[key] =
                json!(totals[key].as_u64().unwrap_or_default() + counter.as_u64().unwrap());
        }
    }
    let histories: Vec<_> = guests.iter().map(|g| &g["history_sha256"]).collect();
    Ok(
        json!({"observers":n,"elapsed_us":elapsed_us,"tip":host["tip"],"histories":histories,
        "traffic":totals,"digest":model.digest()}),
    )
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
