use super::*;
use crate::{
    publication::faults,
    wilds::{Leg, Path as Route, SAMPLE, SIDE},
};
use std::{
    env, fs,
    path::PathBuf,
    process::{self, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = env::temp_dir().join(format!(
            "wildlife test {} {}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
    fn path(&self) -> PathBuf {
        self.0.join("Local herd")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn short() -> Plan {
    let mut plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    plan.paths.truncate(1);
    plan.ticks = 12;
    plan.paths[0].start = [-1024, -1024];
    plan.paths[0].legs = vec![
        Leg {
            ticks: 4,
            step: [512, 512],
        },
        Leg {
            ticks: 4,
            step: [-512, -512],
        },
        Leg {
            ticks: 4,
            step: [512, 512],
        },
    ];
    plan
}

fn advance(start: &Value, stop: u32) -> Operation<'_> {
    Operation::Advance {
        tip: start["tip"].as_str().unwrap(),
        stop,
    }
}

#[test]
fn a_hibernating_group_is_frozen_and_wakes_without_a_catch_up_tick() -> io::Result<()> {
    let tmp = Scratch::new()?;
    let dir = &tmp.path();
    let plan = short();
    let mut world = World::new(plan.clone()).unwrap();
    world.advance().unwrap();
    let before = world.animals([-2, -2]).unwrap();
    let saved = run(plan.clone(), dir, Operation::Save(2))?;
    assert_eq!(saved["traffic"]["parks"], 5);
    let asleep = run(plan.clone(), dir, Operation::Region([-2, -2]))?;
    assert_eq!(asleep["region"]["active"], false);
    assert_eq!(asleep["region"]["animals"], json!(before));
    assert_eq!(asleep["steps"], 0);
    assert!(run(plan.clone(), dir, Operation::Region([2, 2])).is_err());
    let wake = run(plan.clone(), dir, advance(&saved, 7))?;
    assert_eq!(wake["traffic"]["wakes_from_save"], 5);
    assert_eq!(wake["steps"], 5 * 9 * plan.herd as u32);
    world.advance_to(7).unwrap();
    assert_eq!(wake["state"]["digest"], world.digest());
    assert_eq!(wake["state"]["schedule"], world.schedule());
    assert_eq!(wake["state"]["counts"], json!(world.counts()));
    let group = run(plan.clone(), dir, Operation::Region([-2, -2]))?;
    assert_eq!(group["region"]["active"], true);
    assert_eq!(
        group["region"]["animals"],
        json!(world.animals([-2, -2]).unwrap())
    );
    let complete = run(plan.clone(), dir, advance(&wake, 12))?;
    let verified = run(plan, dir, Operation::Check)?;
    assert_eq!(verified["checked"], true);
    assert_eq!(verified["tip"], complete["tip"]);
    Ok(())
}

#[test]
fn disk_and_memory_paths_match_all_actors_and_feeds_after_every_step() -> io::Result<()> {
    let tmp = Scratch::new()?;
    for (case, n) in [1, 32].into_iter().enumerate() {
        let files = Files::acquire(&tmp.0.join(case.to_string()), true)?;
        let mut plan = short();
        plan.herd = 64;
        plan.radius = 4096;
        plan.paths = (0..n)
            .map(|slot| {
                let corner = if slot % 2 == 0 { 4095 } else { -4095 };
                Route {
                    slot,
                    start: [corner * SIDE - 1024, corner * SIDE - 1024],
                    legs: plan.paths[0].legs.clone(),
                }
            })
            .rev()
            .collect();
        let mut world = World::new(plan.clone()).unwrap();
        let mut oracle = World::new(plan).unwrap();
        let mut cache = Cache::new(&files, world.seed, world.density);
        for t in 1..=world.limit {
            step(&mut world, &mut cache, t)?;
            oracle.advance().unwrap();
            assert!(world.sleeping.is_empty());
            assert_eq!(cache.len(), oracle.sleeping_len());
            assert_eq!(world.stats, oracle.stats);
            assert_eq!(world.schedule(), oracle.schedule());
            for k in oracle.active_keys() {
                assert_eq!(world.versioned(k), oracle.versioned(k));
            }
            cache.visit(|k, a| {
                assert_eq!(a, oracle.sleeping[&k]);
                Ok(())
            })?;
            for slot in 0..n {
                let get = |w: &World| {
                    crate::wilds::feed::View::sample(w, slot)
                        .unwrap()
                        .into_actors()
                };
                assert_eq!(get(&world), get(&oracle));
            }
        }
        assert!(cache.traffic.wakes_from_scratch > 0);
        assert!(cache.traffic.scratch_slots < cache.traffic.parks);
    }
    Ok(())
}

#[test]
fn only_the_latest_exact_retry_survives_and_all_failures_keep_the_generation() -> io::Result<()> {
    let tmp = Scratch::new()?;
    let dir = &tmp.path();
    let plan = short();
    let call = |op| run(plan.clone(), dir, op);
    let a = call(Operation::Save(0))?;
    assert!(call(Operation::Save(0)).is_err());
    let b = call(advance(&a, 2))?;
    let file = dir.join(INDEX);
    let contents = fs::read(&file)?;
    let same = call(advance(&a, 2))?;
    assert_eq!(same["tip"], b["tip"]);
    assert_eq!(same["replayed_commit"], true);
    assert_eq!(same["traffic"]["parks"], 0);
    assert_eq!(same["steps"], 0);
    for (parent, stop) in [(&a, 3), (&b, 2), (&b, 1), (&b, 13)] {
        assert!(call(advance(parent, stop)).is_err());
    }
    let mut changed = plan.clone();
    changed.seed += 1;
    assert!(run(changed, dir, Operation::Inspect).is_err());
    assert_eq!(contents, fs::read(file)?);
    let c = call(advance(&b, 7))?;
    assert!(call(advance(&a, 2)).is_err());
    assert_eq!(call(Operation::Check)?["tip"], c["tip"]);
    Ok(())
}

#[test]
fn a_corrupt_scratch_page_never_becomes_a_new_checkpoint() -> io::Result<()> {
    let tmp = Scratch::new()?;
    let plan = short();
    let files = Files::acquire(&tmp.path(), true)?;
    let mut world = World::new(plan).unwrap();
    let mut cache = Cache::new(&files, world.seed, world.density);
    step(&mut world, &mut cache, 2)?;
    fs::write(tmp.path().join("sleep.tmp"), b"broken")?;
    assert!(commit(&files, &world, &mut cache, None).is_err());
    assert!(step(&mut world, &mut cache, 7).is_err());
    assert!(!tmp.path().join(INDEX).exists());
    Ok(())
}

#[test]
fn protect_active_and_dormant_pages_and_check_a_modified_but_plausible_pose() -> io::Result<()> {
    let tmp = Scratch::new()?;
    let dir = &tmp.path();
    let call = |op| run(short(), dir, op);
    let a = call(Operation::Save(2))?;
    let index = dir.join(INDEX);
    let bytes = fs::read(&index)?;
    let pack = dir.join(pack::PACKS[0]);
    let original = fs::read(&pack)?;
    for offset in [0, original.len() - 1] {
        let mut damaged = original.clone();
        damaged[offset] ^= 1;
        fs::write(&pack, damaged)?;
        assert!(call(Operation::Inspect).is_err());
        assert!(call(advance(&a, 12)).is_err());
    }
    fs::write(&pack, &original[..original.len() - 1])?;
    assert!(call(Operation::Inspect).is_err());
    fs::write(&pack, &original)?;
    let mut changed: Published = serde_json::from_slice(&bytes)?;
    changed.state.slot = 9;
    changed.tip = changed.state.tip()?;
    fs::write(&index, serde_json::to_vec(&changed)?)?;
    assert!(call(Operation::Inspect).is_err());
    let mut altered: Published = serde_json::from_slice(&bytes)?;
    altered.state.counts.wakes += 1;
    altered.tip = altered.state.tip()?;
    fs::write(&index, serde_json::to_vec(&altered)?)?;
    assert!(call(Operation::Inspect).is_err());
    fs::write(&index, &bytes)?;
    // A trusted writer can issue a well-formed but incorrect generation.
    // Only the independent replay guarantees agreement with the original plan.
    {
        let files = Files::acquire(dir, false)?;
        let parent = Published::read(&files, &short())?;
        let (mut world, mut cache) = pack::restore(&files, short(), &parent.state)?;
        step(&mut world, &mut cache, 3)?;
        let first = &mut world.active.values_mut().next().unwrap().animals[0];
        first.local[0] += 1;
        commit(&files, &world, &mut cache, Some(parent))?;
    }
    call(Operation::Inspect)?;
    assert!(call(Operation::Check).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuse_linked_archive_and_inactive_slot_without_touching_target() -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let tmp = Scratch::new()?;
    let dir = &tmp.path();
    let initial = run(short(), dir, Operation::Save(2))?;
    let active = dir.join(pack::PACKS[0]);
    let path = tmp.0.join("outside");
    fs::copy(&active, &path)?;
    let posted = fs::read(&path)?;
    symlink(&path, dir.join(pack::PACKS[1]))?;
    assert!(run(short(), dir, advance(&initial, 12)).is_err());
    fs::remove_file(&active)?;
    symlink(&path, &active)?;
    assert!(run(short(), dir, Operation::Inspect).is_err());
    assert_eq!(fs::read(&path)?, posted);
    Ok(())
}

#[test]
fn pause_a_herd_save() -> io::Result<()> {
    let Some(path) = env::var_os("TV_WILD_TEST_DIR") else {
        return Ok(());
    };
    let dir = Path::new(&path);
    let saved = run(short(), dir, Operation::Inspect)?;
    let stage = env::var("TV_WILD_TEST_STAGE").unwrap();
    let (file, point) = stage.split_once(':').unwrap();
    faults::install(file, point, Some(dir.join("paused")));
    run(short(), dir, advance(&saved, 12))?;
    panic!("Writer did not pause")
}

#[test]
fn restart_after_process_loss_preserves_one_complete_generation() -> io::Result<()> {
    let tmp = Scratch::new()?;
    for (i, stage) in [
        "herds-1.bin:active",
        "herds-1.bin:synced",
        "wildlife.json:partial",
        "wildlife.json:verified",
        "wildlife.json:replaced",
    ]
    .into_iter()
    .enumerate()
    {
        let dir = tmp.0.join(i.to_string());
        let before = run(short(), &dir, Operation::Save(2))?;
        let mut child = Command::new(env::current_exe()?)
            .args(["--exact", "wilds::sleep::tests::pause_a_herd_save"])
            .env("TV_WILD_TEST_DIR", &dir)
            .env("TV_WILD_TEST_STAGE", stage)
            .stdout(Stdio::null())
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(20);
        while !dir.join("paused").exists() {
            if let Some(status) = child.try_wait()? {
                panic!("Test writer exited at {stage}: {status}");
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Test did not pause at {stage}");
            }
            thread::sleep(Duration::from_millis(5));
        }
        let busy = run(short(), &dir, Operation::Inspect).is_err();
        child.kill()?;
        child.wait()?;
        assert!(busy);
        let current = run(short(), &dir, Operation::Check)?;
        let committed = stage.ends_with(":replaced");
        assert_eq!(current["state"]["tick"], if committed { 12 } else { 2 });
        let final_state = run(short(), &dir, advance(&before, 12))?;
        assert_eq!(final_state["replayed_commit"], committed);
        assert_eq!(
            run(short(), &dir, Operation::Check)?["tip"],
            final_state["tip"]
        );
    }
    Ok(())
}
