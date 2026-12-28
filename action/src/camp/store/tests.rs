use super::*;
use crate::publication::faults::{Contents, contents, install};
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) struct Scratch(PathBuf);
impl Scratch {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = env::temp_dir().join(format!(
            "taktvale-camp-{}-{}-\u{6797}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub(super) fn path(&self) -> PathBuf {
        self.0.join("world")
    }
    pub(super) fn create(&self, stop: usize) -> Store {
        let p = sample();
        let mut s = Store::create(&self.path(), p.map.clone()).unwrap();
        s.run_plan(&p, stop).unwrap();
        s
    }
    pub(super) fn open(&self) -> Store {
        Store::open(&self.path()).unwrap()
    }
    pub(super) fn restore(&self, prefix: &Contents) -> Store {
        prefix.restore(&self.path());
        let store = self.open();
        assert!(store.repairs.is_empty());
        store
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn sample() -> Plan {
    Plan::read(SAMPLE.as_bytes()).unwrap()
}

struct CompletedPlan {
    files: Contents,
    camp: Camp,
    tip: String,
    at: u64,
    transfer: Vec<u8>,
}

static COMPLETE: LazyLock<CompletedPlan> = LazyLock::new(|| {
    let seed = Scratch::new();
    let writer = seed.create(64);
    // The uninterrupted writer supplies the oracle independently of recovery.
    let (camp, tip, at) = (writer.camp().clone(), writer.tip(), writer.at);
    let transfer = writer.transfer().unwrap();
    drop(writer);
    CompletedPlan {
        files: contents(&seed.path()),
        camp,
        tip,
        at,
        transfer,
    }
});

#[test]
fn restored_histories_keep_independent_locks_and_file_bytes() {
    let a = Scratch::new();
    let b = Scratch::new();
    let first = a.restore(&COMPLETE.files);
    let second = b.restore(&COMPLETE.files);
    assert_eq!(first.camp(), &COMPLETE.camp);
    assert_eq!(first.tip(), COMPLETE.tip);
    assert_eq!(first.transfer().unwrap(), second.transfer().unwrap());
    drop(first);
    drop(second);
    assert_eq!(contents(&a.path()), COMPLETE.files);
    fs::write(a.path().join(HEAD), b"broken").unwrap();
    assert!(Store::open(&a.path()).is_err());
    assert_eq!(contents(&b.path()), COMPLETE.files);
    assert_eq!(b.open().at, 93);
}

#[test]
fn paused_child() {
    let Some(path) = env::var_os("TV_CAMP_TEST_WORLD") else {
        return;
    };
    let root = Path::new(&path);
    let mut s = Store::open(root).unwrap();
    install(
        HEAD,
        &env::var("TV_CAMP_TEST_POINT").unwrap(),
        Some(root.join("paused")),
    );
    s.run_plan(&sample(), s.cursor() as usize + 1).unwrap();
    panic!("expected the test writer to stop");
}

fn kill_at(root: &Path, stage: &str) {
    let mut child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "camp::store::tests::paused_child"])
        .env("TV_CAMP_TEST_WORLD", root)
        .env("TV_CAMP_TEST_POINT", stage)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let ready = root.join("paused");
    while !ready.exists() {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("test writer exited early {status}");
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("writer did not reach {stage}");
        }
        thread::sleep(Duration::from_millis(5));
    }
    let locked = Store::open(root).is_err();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(locked);
}

fn independent<T: Sync>(cases: &[T; 4], check: impl Fn(&T) + Sync) {
    // Limit each test to two writers. Keep each thread-local hook on the
    // same thread as its writer, recovery and final publication.
    let (first, second) = cases.split_at(2);
    thread::scope(|scope| {
        scope.spawn(|| first.iter().for_each(&check));
        second.iter().for_each(&check);
    });
}

#[test]
fn process_loss_at_seams_and_transfers_keeps_the_committed_side() {
    let plan = sample();
    let full = &*COMPLETE;
    assert_eq!(
        full.camp.digest(),
        "08f60fe3e2f124824b28ae567f34e7a4861a8e9c70c2b9cd76dd5dedb678154a"
    );
    assert_eq!(full.at, 93);
    independent(&[8, 12, 13, 21], |&before| {
        let verified = Scratch::new();
        let initial = verified.create(before).camp().clone();
        let replaced = Scratch::new();
        contents(&verified.path()).restore(&replaced.path());
        for (stage, d) in [("verified", verified), ("replaced", replaced)] {
            if before == 8 {
                assert_eq!(initial.pending(1).unwrap().len(), 2);
                assert_eq!(initial.players()[0].at, [254, 254]);
            }
            let mut expected = initial.clone();
            let mut retry = plan.inputs[before];
            kill_at(&d.path(), stage);
            let mut s = d.open();
            let committed = stage == "replaced";
            if committed {
                expected.apply(retry);
            }
            assert_eq!(s.cursor(), before as u64 + u64::from(committed));
            assert_eq!(s.camp(), &expected);
            assert!(s.camp().ledger().balanced);
            s.run_plan(&plan, before + 1).unwrap();
            if before == 8 {
                assert_eq!(s.camp().players()[0].at, [258, 254]);
                assert_eq!(s.camp().progress()[0].highest, 4);
                retry = plan.inputs[5];
            }
            let committed = s.camp().clone();
            let file = d.0.join("retry");
            s.export(&file).unwrap();
            let mut fork = Store::import(&file, &d.0.join("fork")).unwrap();
            assert_eq!(
                fork.step(&fork.tip(), retry).unwrap().status,
                Status::Cached
            );
            assert_eq!(fork.camp(), &committed);
            s.run_plan(&plan, 64).unwrap();
            assert_eq!(s.tip(), full.tip);
            assert_eq!(s.camp(), &full.camp);
            assert!(
                s.transfer().unwrap() == full.transfer,
                "input {before} at {stage}"
            );
        }
    });
}

#[test]
fn interrupted_local_notification_survives_transfer_and_repeated_ack() {
    let d = Scratch::new();
    drop(d.create(35));
    kill_at(&d.path(), "delivered");
    let s = d.open();
    assert_eq!((s.cursor(), s.at), (35, 36));
    let receivers = s.view()["receivers"].clone();
    assert_eq!(receivers[0]["through"], 1);
    assert_eq!(s.camp().progress()[0].acknowledged, 0);
    let file = d.0.join("move.tvc");
    s.export(&file).unwrap();
    drop(s);
    let mut fork = Store::import(&file, &d.0.join("copy")).unwrap();
    fork.run_plan(&sample(), 36).unwrap();
    assert_eq!(fork.at, 37);
    assert_eq!(fork.view()["receivers"], receivers);
    let mut s = d.open();
    assert_eq!(s.notify(&s.tip(), 1).unwrap(), 1);
    assert_eq!(s.tip(), fork.tip());
    assert_eq!(
        s.step(&s.tip(), Input::Ack(Key(1, 1, 1))).unwrap().status,
        Status::Acknowledged
    );
    assert_eq!(s.view()["receivers"], receivers);
    assert_eq!(s.notify(&s.tip(), HISTORY).unwrap(), 28);
    assert_eq!(s.notify(&s.tip(), HISTORY).unwrap(), 0);
    fork.run_plan(&sample(), 64).unwrap();
    assert_eq!(s.camp(), fork.camp());
    assert_eq!(s.view()["receivers"], fork.view()["receivers"]);
    drop(s);
    assert_eq!(d.open().camp(), fork.camp());
}

#[test]
fn injected_write_failures_leave_recoverable_heads() {
    let plan = sample();
    let seed = Scratch::new();
    drop(seed.create(30));
    let prefix = contents(&seed.path());
    for name in [delta(32), snapshot(1), HEAD.to_owned()] {
        independent(&["partial", "flushed", "verified", "replaced"], |&stage| {
            let d = Scratch::new();
            let mut s = d.restore(&prefix);
            // Commit the last good input on the writer that will fail.
            s.run_plan(&plan, 31).unwrap();
            install(&name, stage, None);
            let err = s.run_plan(&plan, 32).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::StorageFull);
            assert!(s.poisoned);
            assert!(s.run_plan(&plan, 32).is_err());
            assert!(s.export(&d.0.join("stale")).is_err());
            drop(s);
            let mut s = d.open();
            assert_eq!(
                s.cursor(),
                31 + u64::from(name == HEAD && stage == "replaced")
            );
            s.run_plan(&plan, 64).unwrap();
            let tip = s.tip();
            assert_eq!(tip, COMPLETE.tip);
            assert_eq!(s.camp(), &COMPLETE.camp);
            assert!(
                s.transfer().unwrap() == COMPLETE.transfer,
                "{name} at {stage}"
            );
            drop(s);
            assert_eq!(d.open().tip(), tip);
        });
    }
}

#[test]
fn retention_survives_rollover_and_expired_generation() {
    let d = Scratch::new();
    let mut image = Image::start(sample().map).unwrap();
    let issue = |n| {
        Input::Issue(Request {
            id: Key(1, 1, n),
            task: Task::Eat,
        })
    };
    for n in 1..=HISTORY as u32 {
        image.apply(Event::Input(issue(n))).unwrap();
    }
    let next = HISTORY as u32 + 1;
    assert_eq!(
        image.apply(Event::Input(issue(next))).unwrap().status,
        Status::Backpressure
    );
    let tip = codec::hash(&image).unwrap();
    let mut s = Store::init(&d.path(), image.cursor, tip, image).unwrap();
    assert_eq!(s.step(&s.tip(), issue(1)).unwrap().status, Status::Cached);
    assert_eq!(s.notify(&s.tip(), 1).unwrap(), 1);
    drop(s);
    let mut s = d.open();
    let camp = s.camp().clone();
    assert_eq!(s.step(&s.tip(), issue(1)).unwrap().status, Status::Resync);
    for n in [2, next] {
        assert_eq!(s.step(&s.tip(), issue(n)).unwrap().status, Status::Cached);
    }
    assert_eq!(s.camp(), &camp);
    assert_eq!(s.camp().progress()[0].retained, HISTORY);
    assert_eq!(
        s.step(
            &s.tip(),
            Input::Renew {
                player: 1,
                generation: 1
            }
        )
        .unwrap()
        .status,
        Status::Busy
    );
    let other = Scratch::new();
    let mut s = other.restore(&COMPLETE.files);
    assert_eq!(
        s.step(
            &s.tip(),
            Input::Renew {
                player: 1,
                generation: 1
            }
        )
        .unwrap()
        .status,
        Status::Updated
    );
    let id = Key(1, 2, 1);
    s.step(
        &s.tip(),
        Input::Issue(Request {
            id,
            task: Task::Eat,
        }),
    )
    .unwrap();
    assert_eq!(s.notify(&s.tip(), 1).unwrap(), 1);
    drop(s);
    let mut s = other.open();
    assert!(s.camp().lookup(id).is_some());
    assert_eq!(s.step(&s.tip(), issue(1)).unwrap().status, Status::Resync);
    assert_eq!(s.view()["receivers"][0]["total"], 28);
}

#[test]
fn rebuild_two_checkpoints_then_rotate_without_rolling_back() {
    let d = Scratch::new();
    let mut s = d.restore(&COMPLETE.files);
    let mut state = s.camp().clone();
    let advance = Input::Advance(60);
    for n in 94..=159 {
        state.apply(advance);
        s.step(&s.tip(), advance).unwrap();
        assert_eq!(s.at, n);
    }
    let tip = s.tip();
    drop(s);
    let entries = fs::read_dir(d.path()).unwrap().count();
    assert_eq!(entries, 102);
    fs::remove_file(d.path().join(snapshot(4))).unwrap();
    fs::write(d.path().join(snapshot(3)), b"truncated").unwrap();
    let mut s = d.open();
    assert_eq!((s.checkpoint, s.replayed), (64, 95));
    assert_eq!(s.camp(), &state);
    assert_eq!(s.tip(), tip);
    install(HEAD, "verified", None);
    assert!(s.step(&tip, advance).is_err());
    drop(s);
    let mut s = d.open();
    assert_eq!((s.checkpoint, s.replayed), (128, 31));
    assert_eq!(s.tip(), tip);
    s.step(&tip, advance).unwrap();
    drop(s);
    for group in [5, 4] {
        fs::remove_file(d.path().join(snapshot(group))).unwrap();
    }
    let mut s = d.open();
    assert_eq!((s.checkpoint, s.replayed), (96, 64));
    for _ in 0..96 {
        s.step(&s.tip(), advance).unwrap();
    }
    let tip = s.tip();
    drop(s);
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), entries);
    assert_eq!(d.open().tip(), tip);
}

#[test]
fn rejects_broken_history_and_incompatible_storage() {
    let d = Scratch::new();
    COMPLETE.files.restore(&d.path());
    let snap = d.path().join(snapshot(2));
    let checkpoint = fs::read(&snap).unwrap();
    fs::write(&snap, b"TVCAMP03").unwrap();
    assert!(matches!(Store::open(&d.path()),Err(e) if e.kind()==io::ErrorKind::Unsupported));
    fs::write(&snap, checkpoint).unwrap();
    let head = d.path().join(HEAD);
    let bytes = fs::read(&head).unwrap();
    for cut in [0, 7, 56, bytes.len() - 1] {
        fs::write(&head, &bytes[..cut]).unwrap();
        assert!(Store::open(&d.path()).is_err());
    }
    fs::write(&head, &bytes).unwrap();
    let path = d.path().join(delta(92));
    let original = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(Store::open(&d.path()).is_err());
    let f: Frame<Change> = codec::decode(Kind::Change, &original).unwrap();
    fs::write(
        &path,
        codec::encode(Kind::Change, f.at, [0; 32], &f.item).unwrap(),
    )
    .unwrap();
    assert!(Store::open(&d.path()).is_err());
    let forged = Change {
        result: [0; 32],
        ..f.item
    };
    fs::write(
        &path,
        codec::encode(Kind::Change, f.at, f.link, &forged).unwrap(),
    )
    .unwrap();
    assert!(Store::open(&d.path()).is_err());
    fs::write(path, original).unwrap();
    assert_eq!(d.open().at, 93);
}

#[test]
fn validates_input_history_and_refuses_to_overwrite() {
    let d = Scratch::new();
    let mut s = d.create(8);
    let mut plan = sample();
    let tip = s.tip();
    assert!(s.run_plan(&plan, 7).is_err());
    assert!(s.run_plan(&plan, 65).is_err());
    plan.inputs.swap(1, 2);
    assert!(s.run_plan(&plan, 64).is_err());
    plan = sample();
    plan.map.content += 1;
    assert!(s.run_plan(&plan, 64).is_err());
    plan = sample();
    plan.inputs[63] = Input::Advance(0);
    assert!(s.run_plan(&plan, 9).is_err());
    assert!(s.step(&tip, Input::Advance(0)).is_err());
    assert!(s.step("stale", Input::Advance(1)).is_err());
    assert!(s.notify(&tip, 0).is_err());
    assert_eq!(s.tip(), tip);
    assert!(Store::create(&d.path(), sample().map).is_err());
    assert!(Store::open(&d.path()).is_err());
    assert!(s.export(&d.path().join("staging.tmp")).is_err());
    let file = d.0.join("closed");
    s.export(&file).unwrap();
    assert!(s.export(&file).is_err());
    assert!(Store::import(&file, &d.path()).is_err());
    let mut copy = Store::import(&file, &d.0.join("copy")).unwrap();
    s.run_plan(&sample(), 64).unwrap();
    copy.run_plan(&sample(), 64).unwrap();
    assert_eq!(copy.tip(), s.tip());
    assert_eq!(copy.camp(), s.camp());
}

#[test]
fn rejects_damaged_and_impossible_archives_before_creating_a_world() {
    let d = Scratch::new();
    let s = d.restore(&COMPLETE.files);
    let path = d.0.join("bad");
    let rejected = d.0.join("rejected");
    let check = |data: &[u8]| {
        fs::write(&path, data).unwrap();
        assert!(Store::import(&path, &rejected).is_err());
        assert!(!rejected.exists());
    };
    let original = codec::encode(Kind::Transfer, s.at, s.tip, &s.image).unwrap();
    for i in [0, 6, 8, 9, 12, 34, 55, 56, original.len() - 1] {
        let mut data = original.clone();
        data[i] ^= 1;
        check(&data);
    }
    check(&[original.as_slice(), b" "].concat());
    check(&vec![0; Kind::Transfer.limit() as usize + 1]);
    let mut image = s.image.clone();
    image.camp.players[1].pack[2] += 1;
    check(&codec::encode(Kind::Transfer, s.at, s.tip, &image).unwrap());
    image = s.image.clone();
    image.camp.accounts[0].acknowledged = u32::MAX;
    check(&codec::encode(Kind::Transfer, s.at, s.tip, &image).unwrap());
    image = s.image.clone();
    image.camp.accounts[0].history[0].from = [512, 512];
    check(&codec::encode(Kind::Transfer, s.at, s.tip, &image).unwrap());
    check(&codec::encode(Kind::Transfer, s.at + 1, s.tip, &s.image).unwrap());
}

#[cfg(unix)]
#[test]
fn symlinks_cannot_redirect_a_checkpoint_or_staging_file() {
    use std::os::unix::fs::symlink;
    let d = Scratch::new();
    let mut s = d.create(31);
    let path = d.0.join("outside");
    fs::write(&path, b"unchanged").unwrap();
    symlink(&path, d.path().join("staging.tmp")).unwrap();
    assert!(s.run_plan(&sample(), 32).is_err());
    drop(s);
    assert_eq!(fs::read(&path).unwrap(), b"unchanged");
    assert_eq!(d.open().cursor(), 31);
    fs::remove_file(d.path().join("staging.tmp")).unwrap();
    let mut s = d.open();
    s.run_plan(&sample(), 32).unwrap();
    drop(s);
    let checkpoint = d.path().join(snapshot(1));
    fs::remove_file(&checkpoint).unwrap();
    symlink(&path, checkpoint).unwrap();
    assert!(Store::open(&d.path()).is_err());
}

#[cfg(windows)]
#[test]
fn sharing_violation_does_not_advance_the_head() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Scratch::new();
    let mut s = d.create(31);
    let head = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(d.path().join(HEAD))
        .unwrap();
    assert!(s.run_plan(&sample(), 32).is_err());
    drop(head);
    drop(s);
    assert_eq!(d.open().cursor(), 31);
}
