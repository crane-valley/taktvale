use super::*;

mod regions;

const PLACEMENT: &[u8] = include_bytes!("../../../examples/cedar-ownership.json");

#[test]
fn carriers_share_the_boundary_and_keep_distinct_loads() -> io::Result<()> {
    let run = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let report = run.run(
        Operation::Trace {
            first: 57,
            count: 1,
        },
        Schedule::default(),
    )?;
    let moves = report["turns"][0]["moves"].as_array().unwrap();
    for (seat, first) in [(1, 0), (3, 4)] {
        let row = moves.iter().find(|r| r["entity"] == seat).unwrap();
        assert_eq!(
            row["from"]["bundle"],
            json!({"log":111,"first":first,"count":4})
        );
        assert_eq!(row["to"]["bundle"], row["from"]["bundle"]);
        assert_eq!(row["from"]["feet"]["region"][2], 1000000);
        assert_eq!(row["to"]["feet"]["region"][2], 999999);
    }
    Ok(())
}

fn configured(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(PLACEMENT).unwrap();
    change(&mut v);
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn schedules_preserve_every_transition_and_the_reference_trace() -> io::Result<()> {
    for plan in [CEDAR, SAMPLE, HEARTH, FROSTBANK] {
        let trial = Trial::read(plan.as_bytes(), PLACEMENT)?;
        let reference = trial.run(Operation::Run, Schedule::default())?;
        let mut base = Record::new(&trial.mission)?;
        base.advance_to(trial.mission.ticks())?;
        for field in ["state", "solids", "trace_sha256", "complete", "success"] {
            assert_eq!(base.summary()[field], reference["state"]["crossing"][field]);
        }
        for (workers, delivery) in [
            (1, Delivery::Late),
            (2, Delivery::Reverse),
            (4, Delivery::Direct),
        ] {
            let actual = trial.run(
                Operation::Run,
                Schedule {
                    workers,
                    delivery,
                    host: Host::Offline,
                },
            )?;
            assert_eq!(actual["state"], reference["state"]);
            let stats = &actual["pages"]["counts"];
            assert!(stats["prepared"].as_u64().unwrap() > 1);
            assert!(stats["peak_resident"].as_u64().unwrap() <= 5);
            match delivery {
                Delivery::Reverse => assert!(stats["reversed_batches"].as_u64().unwrap() > 0),
                Delivery::Late => {
                    assert!(stats["fallbacks"].as_u64().unwrap() > 0);
                    assert_eq!(stats["fallbacks"], stats["discarded"]);
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[test]
fn no_actor_or_cargo_depends_on_cell_size_or_world_offset() -> io::Result<()> {
    let run =
        |cfg: &[u8]| Trial::read(CEDAR.as_bytes(), cfg)?.run(Operation::Run, Schedule::default());
    let base = run(PLACEMENT)?;
    let end = &base["state"];
    let timber = &end["owners"]["timber"];
    assert_eq!(
        *timber,
        json!({"harvested":8,"at_log":0,"delivered":8,"available":0,"building":6,"fuel":2})
    );
    let shifted = run(&configured(|v| {
        v["cell_metres"] = json!(16);
        v["anchor"]["region"] = json!([-2147483647_i64, -1, 2147483646]);
        v["first_tick"] = json!((u64::MAX - 248).to_string());
    }))?;
    assert_eq!(shifted["state"]["world_tick"], u64::MAX.to_string());
    assert_ne!(shifted["state"]["tip"], end["tip"]);
    assert_eq!(shifted["state"]["crossing"], end["crossing"]);
    assert_eq!(shifted["state"]["owners"]["timber"], *timber);
    for (pointer, value) in [
        ("/anchor/local/0", json!(262144)),
        ("/cell_metres", json!(3)),
        ("/first_tick", json!((u64::MAX - 247).to_string())),
        ("/first_tick", json!("01")),
        ("/first_tick", json!(0)),
        ("/version", json!(2)),
        ("/anchor/region/2", json!(i32::MAX)),
    ] {
        let config = configured(|v| *v.pointer_mut(pointer).unwrap() = value);
        assert!(Trial::read(CEDAR.as_bytes(), &config).is_err(), "{pointer}");
    }
    Ok(())
}

#[test]
fn takes_follow_the_recorded_lanes_and_never_extend_a_partial_take() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let brief = trial.run(
        Operation::Trace {
            first: 0,
            count: 58,
        },
        Schedule::default(),
    )?;
    let mut live = Live::new(&trial.mission)?;
    live.guide_to(8)?;
    live.step([Action::Wait; 4])?;
    live.guide_to(58)?;
    let saved = live.capture()?;
    let take = Trial::read(&serde_json::to_vec(&saved)?, PLACEMENT)?;
    let result = take.run(Operation::Run, Schedule::default())?;
    assert_eq!(result["state"]["boundary"], 58);
    assert_eq!(result["state"]["crossing"], live.summary()?);
    assert_ne!(result["state"]["tip"], brief["state"]["tip"]);
    assert_eq!(result["state"]["owners"]["timber"]["harvested"], 0);
    assert!(
        take.run(
            Operation::Trace {
                first: 58,
                count: 1
            },
            Schedule::default()
        )
        .is_err()
    );
    assert!(
        take.run(
            Operation::Trace {
                first: u32::MAX,
                count: 1
            },
            Schedule::default()
        )
        .is_err()
    );
    Ok(())
}

use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!(
            "crossing owners {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pause_owner_commit() -> io::Result<()> {
    let Some(path) = env::var_os("TV_OWNER_TEST_DIR") else {
        return Ok(());
    };
    let dir = Path::new(&path);
    let stage = env::var("TV_OWNER_TEST_STAGE").unwrap();
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let run = |op| {
        if stage.contains(':') {
            trial.partitioned(op, Schedule::default(), 1)
        } else {
            trial.run(op, Schedule::default())
        }
    };
    let report = run(Operation::Inspect(dir))?;
    let tip = report["state"]["tip"].as_str().unwrap();
    let (file, point) = stage.split_once(':').unwrap_or(("owners.json", &stage));
    crate::publication::faults::install(file, point, Some(dir.join("paused")));
    run(Operation::Advance { dir, tip, stop: 58 })?;
    panic!("Writer should stop at the requested publication point")
}

fn stop_writer(trial: &Trial, dir: &Path, stage: &str) -> io::Result<()> {
    let mut child = Command::new(env::current_exe()?)
        .args(["--exact", "crossing::ownership::tests::pause_owner_commit"])
        .env("TV_OWNER_TEST_DIR", dir)
        .env("TV_OWNER_TEST_STAGE", stage)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let at = Instant::now();
    let flag = dir.join("paused");
    while !flag.exists() {
        if let Some(status) = child.try_wait()? {
            panic!("Test writer exited early {status}");
        }
        if at.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("No publication signal at {stage}");
        }
        thread::sleep(Duration::from_millis(5));
    }
    let locked = if stage.contains(':') {
        trial
            .partitioned(Operation::Inspect(dir), Schedule::default(), 1)
            .is_err()
    } else {
        trial
            .run(Operation::Inspect(dir), Schedule::default())
            .is_err()
    };
    child.kill()?;
    child.wait()?;
    assert!(locked);
    Ok(())
}

#[test]
fn process_loss_during_a_loaded_group_transfer_publishes_exactly_one_side() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let expected = trial.run(Operation::Run, Schedule::default())?;
    let a = trial.run(
        Operation::Trace {
            first: 57,
            count: 1,
        },
        Schedule::default(),
    )?;
    let before = &a["before"];
    let after = &a["state"];
    let tip = before["tip"].as_str().unwrap();
    for stage in ["partial", "flushed", "verified", "replaced"] {
        let scratch = Scratch::new()?;
        let dir = &scratch.0.join("checkpoint");
        let created = trial.run(Operation::Create { dir, stop: 57 }, Schedule::default())?;
        assert_eq!(created["state"], *before);
        stop_writer(&trial, dir, stage)?;
        let loaded = trial.run(Operation::Inspect(dir), Schedule::default())?;
        let published = stage == "replaced";
        assert_eq!(loaded["state"], *if published { after } else { before });
        let run = || {
            trial.run(
                Operation::Advance { dir, tip, stop: 58 },
                Schedule {
                    workers: 2,
                    delivery: Delivery::Late,
                    ..Schedule::default()
                },
            )
        };
        let committed = run()?;
        assert_eq!(committed["state"], *after);
        assert_eq!(committed["replayed_commit"], published);
        let disk = fs::read(dir.join("owners.json"))?;
        assert_eq!(run()?["replayed_commit"], true);
        assert!(
            trial
                .run(
                    Operation::Advance { dir, tip, stop: 59 },
                    Schedule::default()
                )
                .is_err()
        );
        assert_eq!(
            trial.run(Operation::Resume(dir), Schedule::default())?["state"],
            expected["state"]
        );
        assert_eq!(disk, fs::read(dir.join("owners.json"))?);
    }
    Ok(())
}

#[test]
fn wrong_source_receipt_or_invented_cargo_is_rejected() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let temp = Scratch::new()?;
    let dir = &temp.0.join("world");
    let base = trial.run(Operation::Create { dir, stop: 57 }, Schedule::default())?;
    let tip = base["state"]["tip"].as_str().unwrap();
    trial.run(
        Operation::Advance { dir, tip, stop: 58 },
        Schedule::default(),
    )?;
    let path = dir.join("owners.json");
    let bytes = fs::read(&path)?;
    let other = Trial::read(
        CEDAR.as_bytes(),
        &configured(|v| v["first_tick"] = json!("0")),
    )?;
    assert!(
        other
            .run(Operation::Resume(dir), Schedule::default())
            .is_err()
    );
    for ptr in [
        "/state/owners/residents/0/bundle/count",
        "/state/owners/residents/0/generation",
        "/state/owners/timber/available",
        "/previous/tip",
        "/state/tip",
        "/state/crossing/state/pending",
    ] {
        let mut v: Value = serde_json::from_slice(&bytes)?;
        *v.pointer_mut(ptr).unwrap() = json!(99);
        fs::write(&path, serde_json::to_vec(&v)?)?;
        assert!(
            trial
                .run(Operation::Resume(dir), Schedule::default())
                .is_err(),
            "{ptr}"
        );
    }
    Ok(())
}

#[test]
fn missing_destination_support_cannot_commit_part_of_a_group() -> io::Result<()> {
    let trial = Trial::read(CEDAR.as_bytes(), PLACEMENT)?;
    let mut cache = Cache::new(trial.grid, 2, Delivery::Reverse)?;
    let mut session = Session::start(&trial, &mut cache)?;
    session.advance(57, false)?;
    let before = session.owners;
    let turn = session.live.step(trial.inputs[57])?;
    let next = before.propose(trial.grid, &turn.frame, &trial.mission)?;
    assert_eq!(before.moves(&next).len(), 2);
    let valid = session.live.view()?;
    let mut unsupported = valid.clone();
    unsupported.solids.retain(|solid| solid.id != 1);
    assert!(session.cache.admit(&unsupported, next.members()).is_err());
    assert_eq!(session.owners, before);
    session.cache.admit(&valid, next.members())?;
    Ok(())
}

#[test]
fn cutting_a_tree_rejects_an_in_flight_path_and_restores_the_same_frontier() -> io::Result<()> {
    let mut plan: Value = serde_json::from_str(CEDAR)?;
    plan["budget"]["per_tick"] = json!(1);
    let trial = Trial::read(&serde_json::to_vec(&plan)?, PLACEMENT)?;
    let mut control = Record::new(&trial.mission)?;
    let mut live = Live::new(&trial.mission)?;
    let mut cache = Cache::new(trial.grid, 2, Delivery::Direct)?;
    for &input in &trial.inputs {
        let expected = control.advance()?;
        let actual = cache.step(&mut live, input)?;
        assert_eq!(actual, expected, "input {}", expected.frame.tick);
        if actual.frame.tick == 8 {
            assert_eq!(actual.frame.after.supplies.felled_by, Some(1));
            assert_eq!(actual.frame.ai, Decision::Searching);
        }
    }
    let results = cache.finish(json!({}))?;
    let counts = &results["navigation"];
    assert!(counts["superseded"].as_u64().unwrap() >= 1);
    assert!(counts["applied"].as_u64().unwrap() > 0);
    let scratch = Scratch::new()?;
    let dir = &scratch.0.join("fork");
    let host = Schedule {
        workers: 2,
        delivery: Delivery::Reverse,
        host: Host::Player,
    };
    let saved = trial.run(Operation::Create { dir, stop: 8 }, host)?;
    let reference = trial.run(Operation::Run, Schedule::default())?;
    for (delivery, workers) in [
        (Delivery::Direct, 1),
        (Delivery::Reverse, 4),
        (Delivery::Late, 2),
    ] {
        let other = Schedule {
            delivery,
            workers,
            host: Host::Dedicated,
        };
        let replay = trial.run(Operation::Resume(dir), other)?;
        assert_eq!(replay["state"], reference["state"]);
        let work = &replay["navigation"];
        assert_eq!(work["expansions"], reference["navigation"]["expansions"]);
        assert_eq!(work["slices"], reference["navigation"]["slices"]);
        if delivery == Delivery::Late {
            assert!(work["expired"].as_u64().unwrap() > 0);
            assert_eq!(work["applied"], 0);
        }
    }
    assert_eq!(
        trial.run(Operation::Inspect(dir), host)?["state"],
        saved["state"]
    );
    Ok(())
}
