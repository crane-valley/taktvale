use super::*;
use crate::{Action, Id, Side, session::Operation};
use std::{
    env,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

struct Cleanup(PathBuf);
impl Cleanup {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!("taktvale-世界-{}-{n}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root.join("world"))
    }
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}

fn arena() -> Arena {
    let mut a = Arena::default();
    a.spawn(0, Side::Player, 2, 2, 20).unwrap();
    a.spawn(1, Side::Enemy, 3, 2, 20).unwrap();
    a
}
fn attack(session: u32, target: u32) -> Delivery {
    Delivery {
        session,
        actor: Id(0, 1),
        connection: 1,
        operation: Operation::Input {
            target,
            action: Action::Attack,
        },
    }
}

#[test]
fn exclusive_writer_restores_only_closed_ticks() {
    let path = Cleanup::new();
    let mut world = World::create(&path.0, arena()).unwrap();
    assert!(World::create(&path.0, arena()).is_err());
    assert!(World::resume(&path.0, true).is_err());
    assert_eq!(world.deliver(attack(1, 5)).unwrap(), Receipt::Queued);
    let (first, _) = world.advance().unwrap();
    drop(world);
    let mut resumed = World::resume(&path.0, false).unwrap();
    assert_eq!(resumed.snapshot().unwrap(), first.after.save());
    assert_eq!(resumed.generation(), 2);
    assert_eq!(
        resumed.deliver(attack(1, 1)).unwrap(),
        Receipt::StaleSession
    );
    let mut expected = first.after;
    for _ in 0..6 {
        assert_eq!(resumed.advance().unwrap().0, expected.step(&[]).unwrap());
    }
}

#[test]
fn staged_write_failure_stops_admission_and_preserves_last_snapshot() {
    let path = Cleanup::new();
    let mut world = World::create(&path.0, arena()).unwrap();
    let last = world.advance().unwrap().0.after;
    let busy = path.0.join(STAGING);
    fs::create_dir(&busy).unwrap();
    assert!(world.advance().is_err());
    assert!(world.snapshot().is_err());
    assert!(world.deliver(attack(1, 2)).is_err());
    assert!(world.advance().is_err());
    drop(world);
    fs::remove_dir(&busy).unwrap();
    assert_eq!(
        World::resume(&path.0, false).unwrap().snapshot().unwrap(),
        last.save()
    );
}

#[test]
fn two_backup_generations_survive_corruption_without_reusing_session_ids() {
    let path = Cleanup::new();
    let mut world = World::create(&path.0, arena()).unwrap();
    for _ in 0..4 {
        world.advance().unwrap();
    }
    let saved = world.snapshot().unwrap();
    drop(world);
    let mut world = World::resume(&path.0, false).unwrap();
    world.advance().unwrap();
    world.advance().unwrap();
    drop(world);
    fs::remove_file(path.0.join(SLOTS[0])).unwrap();
    let other = path.0.join(SLOTS[2]);
    let mut bad = fs::read(&other).unwrap();
    bad[10] ^= 1;
    fs::write(other, bad).unwrap();
    assert!(World::resume(&path.0, false).is_err());
    let mut world = World::resume(&path.0, true).unwrap();
    assert_eq!(world.damaged_on_open(), 2);
    assert_eq!(world.generation(), 3);
    assert_eq!(world.snapshot().unwrap(), saved);
    assert_eq!(world.deliver(attack(2, 4)).unwrap(), Receipt::StaleSession);
    world.advance().unwrap();
    world.advance().unwrap();
    drop(world);
    assert_eq!(World::resume(&path.0, false).unwrap().damaged_on_open(), 0);
}

#[test]
fn reject_unknown_versions_or_invalid_generation_even_in_recovery() {
    let path = Cleanup::new();
    drop(World::create(&path.0, arena()).unwrap());
    let state = path.0.join(SLOTS[1]);
    fs::write(&state, b"TVW2").unwrap();
    assert!(World::resume(&path.0, true).is_err());
    fs::remove_file(state).unwrap();
    let epoch = path.0.join(EPOCH);
    fs::write(&epoch, b"TVE1").unwrap();
    assert!(World::resume(&path.0, true).is_err());
    fs::write(epoch, encode(b"TVE1", u32::MAX, &[])).unwrap();
    assert!(World::resume(&path.0, true).is_err());
}
#[test]
fn interrupted_writer() {
    let Some(cut) = env::var_os("TAKTVALE_TEST_CUT") else {
        return;
    };
    let root = Path::new("world");
    let mut world = if cut == "ring-partial" || cut == "ring-published" {
        World::create_ring(root, arena()).unwrap()
    } else {
        World::create(root, arena()).unwrap()
    };
    assert_eq!(world.deliver(attack(1, 0)).unwrap(), Receipt::Queued);
    world.advance().unwrap();
    world.deliver(attack(1, 6)).unwrap();
    if cut == "ring-partial" {
        use std::io::{Seek, SeekFrom};
        let (next, _) = world.session.advance().unwrap();
        let mut f = File::options()
            .write(true)
            .open(root.join(ring::NAME))
            .unwrap();
        f.seek(SeekFrom::Start(8192)).unwrap();
        f.write_all(&encode(b"TVW1", 1, &next.after.save())[..44])
            .unwrap();
        f.sync_all().unwrap();
    } else if cut == "partial" {
        let mut partial = File::create_new(root.join(STAGING)).unwrap();
        partial.write_all(b"TVW1").unwrap();
        partial.sync_all().unwrap();
    } else if cut == "staged" {
        let (next, _) = world.session.advance().unwrap();
        let mut staged = File::create_new(root.join(STAGING)).unwrap();
        staged
            .write_all(&encode(b"TVW1", 1, &next.after.save()))
            .unwrap();
        staged.sync_all().unwrap();
    } else {
        assert!(cut == "published" || cut == "ring-published");
        world.advance().unwrap();
    }
    File::create_new("ready").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(30));
    panic!("Controller did not terminate the writer");
}

#[test]
fn killed_writer_releases_lock_and_replays_from_the_last_published_tick() {
    use std::time::{Duration, Instant};
    for cut in [
        "partial",
        "staged",
        "published",
        "ring-partial",
        "ring-published",
    ] {
        let path = Cleanup::new();
        let root = path.0.parent().unwrap();
        let mut child = Command::new(env::current_exe().unwrap())
            .current_dir(root)
            .args(["--exact", "world::tests::interrupted_writer"])
            .env("TAKTVALE_TEST_CUT", cut)
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !root.join("ready").exists() {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("Writer stopped early: {status}");
            }
            if start.elapsed() > Duration::from_secs(10) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Timed out waiting for writer");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let blocked = World::resume(&path.0, false).is_err();
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(blocked);
        if cut == "ring-partial" {
            assert!(World::resume(&path.0, false).is_err());
        }
        let mut world = World::resume(&path.0, cut == "ring-partial").unwrap();
        assert_eq!(world.damaged_on_open(), usize::from(cut == "ring-partial"));
        assert_eq!(world.deliver(attack(1, 6)).unwrap(), Receipt::StaleSession);
        let mut expected = arena();
        expected
            .step(&[crate::Command {
                actor: Id(0, 1),
                action: Action::Attack,
            }])
            .unwrap();
        if cut == "published" || cut == "ring-published" {
            expected.step(&[]).unwrap();
        }
        assert_eq!(world.snapshot().unwrap(), expected.save());
        for _ in 0..7 {
            assert_eq!(world.advance().unwrap().0, expected.step(&[]).unwrap());
        }
    }
}

#[test]
fn damaged_placeholder_requires_recovery_and_is_repaired_before_an_empty_slot() {
    for name in [SLOTS[1], SLOTS[2]] {
        let path = Cleanup::new();
        drop(World::create(&path.0, arena()).unwrap());
        let file = path.0.join(name);
        let mut bytes = fs::read(&file).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&file, bytes).unwrap();
        assert!(World::resume(&path.0, false).is_err());
        let mut resumed = World::resume(&path.0, true).unwrap();
        assert_eq!(resumed.damaged_on_open(), 1);
        assert_eq!(resumed.snapshot().unwrap(), arena().save());
        resumed.advance().unwrap();
        drop(resumed);
        assert_eq!(World::resume(&path.0, false).unwrap().damaged_on_open(), 0);
    }
}

#[cfg(unix)]
#[test]
fn releasing_writer_unlocks_even_if_another_descriptor_is_open() {
    let path = Cleanup::new();
    let world = World::create(&path.0, arena()).unwrap();
    let inherited = world.store.lock.try_clone().unwrap();
    assert!(World::resume(&path.0, false).is_err());
    drop(world);
    let reopened = World::resume(&path.0, false).unwrap();
    drop(inherited);
    assert!(World::resume(&path.0, false).is_err());
    drop(reopened);
}

#[test]
fn ring_reuses_space_recovers_two_backups_and_refuses_mixed_layouts() {
    let path = Cleanup::new();
    let mut w = World::create_ring(&path.0, arena()).unwrap();
    let file = path.0.join(ring::NAME);
    let mut history = vec![w.snapshot().unwrap()];
    for _ in 0..20 {
        w.advance().unwrap();
        history.push(w.snapshot().unwrap());
    }
    drop(w);
    let mut bytes = fs::read(&file).unwrap();
    assert_eq!(bytes.len(), 12288);
    let held = World::resume(&path.0, false).unwrap();
    assert_eq!(held.snapshot().unwrap(), history[20]);
    assert!(World::resume(&path.0, false).is_err());
    drop(held);
    bytes[4096 + 17] ^= 1;
    bytes[8192 + 35] ^= 1;
    fs::write(&file, &bytes).unwrap();
    assert!(World::resume(&path.0, false).is_err());
    let mut recovered = World::resume(&path.0, true).unwrap();
    assert_eq!(recovered.generation(), 3);
    assert_eq!(recovered.damaged_on_open(), 2);
    assert_eq!(recovered.snapshot().unwrap(), history[18]);
    for saved in &history[19..] {
        recovered.advance().unwrap();
        assert_eq!(&recovered.snapshot().unwrap(), saved);
    }
    drop(recovered);
    drop(World::resume(&path.0, false).unwrap());
    let extra = path.0.join(SLOTS[0]);
    fs::write(&extra, b"unrelated").unwrap();
    assert!(World::resume(&path.0, true).is_err());
    fs::remove_file(extra).unwrap();
    File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_len(8192)
        .unwrap();
    assert!(World::resume(&path.0, true).is_err());
}
