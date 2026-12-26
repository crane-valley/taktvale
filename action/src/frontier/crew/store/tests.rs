use super::*;
use crate::{
    frontier::{Button, SAMPLE},
    publication::faults,
};
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

fn sample() -> Mission {
    Mission::read(SAMPLE.as_bytes()).unwrap()
}
fn seed() -> Log {
    Log::new(sample()).unwrap()
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = env::temp_dir().join(format!(
            "taktvale-ford-{}-{}-\u{5ddd}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn dir(&self) -> PathBuf {
        self.0.join("trip")
    }
    fn open(&self) -> Log {
        Log::open(&self.dir()).unwrap()
    }
    fn create(&self, at: u32) -> Log {
        let mut log = seed().persist(&self.dir()).unwrap();
        log.advance_to(at).unwrap();
        log
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manual() -> Input {
    Input {
        x: -1,
        z: -1,
        button: Button::Dodge,
    }
}
fn altered(log: &Log) -> Turn {
    let mut commands = log.game().scripted();
    commands[1] = manual();
    Turn {
        commands,
        players: 3,
    }
}

#[test]
fn append_only_matching_prefixes_and_export_outside_the_root() {
    let tmp = Scratch::new();
    let mut first = seed();
    first.advance_to(221).unwrap();
    let mut recording = Log::restore(&first.save()).unwrap();
    recording.commit(altered(&recording)).unwrap();
    recording.advance_to(1019).unwrap();
    let save = recording.save();
    let mut disk = first.persist(&tmp.dir()).unwrap();
    assert!(disk.stored());
    assert!(Log::open(&tmp.dir()).is_err());
    assert!(seed().persist(&tmp.dir()).is_err());
    disk.append(&save).unwrap();
    disk.append(&save).unwrap();
    disk.advance_to(1019).unwrap();
    assert!(disk.advance_to(1018).is_err());
    assert!(disk.advance_to(MAX_TICKS + 1).is_err());
    assert!(disk.append(&seed().save()).is_err());
    let mut other = seed();
    other.advance_to(1020).unwrap();
    assert!(disk.append(&other.save()).is_err());
    let mut m = sample();
    m.ticks -= 1;
    let mut other = Log::new(m).unwrap();
    other.append(&save).unwrap_err();
    other.advance_to(1020).unwrap();
    assert!(disk.append(&other.save()).is_err());
    let mut bad = save.clone();
    bad.trace.clear();
    assert!(disk.append(&bad).is_err());
    assert_eq!(disk.save(), save);
    let out = tmp.0.join("portable.json");
    assert!(disk.export(&tmp.dir().join("extra.json")).is_err());
    disk.export(&out).unwrap();
    assert!(disk.export(&out).is_err());
    let portable = Save::read(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(portable.verify().unwrap().save(), save);
    assert!(
        Guest::connect(disk, 1, 0)
            .err()
            .unwrap()
            .to_string()
            .contains("host")
    );
    let reopened = tmp.open();
    assert_eq!(reopened.save(), save);
    assert_eq!(reopened.turn(221).unwrap().players, 0);
    assert_eq!(reopened.turn(221).unwrap().commands[1], manual());
    assert_eq!(fs::read_dir(tmp.dir()).unwrap().count(), 3);
    assert_eq!(
        fs::metadata(tmp.dir().join(TAPE)).unwrap().len() as usize,
        START + (sample().ticks as usize - 221) * 3
    );
}

#[test]
fn rejected_targets_leave_the_committed_game_unchanged() {
    let tmp = Scratch::new();
    let mut log = tmp.create(901);
    let before = log.save();
    assert!(log.advance_to(3519).is_err());
    assert_eq!(log.save(), before);
    drop(log);
    let mut log = tmp.open();
    assert_eq!(log.save(), before);
    log.advance_to(3518).unwrap();
    assert!(log.done());
    let end = log.save();
    drop(log);
    let stored = tmp.open();
    assert_eq!(stored.save(), end);
    assert!(Host::bind(stored, 0, 2, true).is_err());
}

#[test]
fn corrupt_or_missing_committed_bytes_never_roll_back() {
    let tmp = Scratch::new();
    let before = tmp.create(541).save();
    for name in [BASE, TAPE] {
        let path = tmp.dir().join(name);
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(Log::open(&tmp.dir()).is_err());
        let mut changed = bytes.clone();
        changed[0] ^= 1;
        for invalid in [&changed[..], &bytes[1..], &[&bytes[..], b"z"].concat()] {
            fs::write(&path, invalid).unwrap();
            assert!(Log::open(&tmp.dir()).is_err());
        }
        fs::write(&path, bytes).unwrap();
    }
    let path = tmp.dir().join(TAPE);
    let good = fs::read(&path).unwrap();
    let slot = MARK.iter().position(|v| *v == good[0]).unwrap();
    for idx in [
        0,
        offset(slot),
        offset(slot) + 8,
        offset(slot) + 40,
        offset(slot) + 43,
        offset(slot) + 44,
        offset(slot) + BODY,
        START,
        START + 3 * 541 - 1,
    ] {
        let mut data = good.clone();
        data[idx] ^= if idx == 0 { 0xff } else { 1 };
        fs::write(&path, data).unwrap();
        assert!(Log::open(&tmp.dir()).is_err());
    }
    let mut interrupted = good;
    interrupted[START + 3 * 541..].fill(0xff);
    interrupted[offset(1 - slot)..offset(1 - slot) + HEAD].fill(0xab);
    fs::write(&path, interrupted).unwrap();
    fs::write(tmp.dir().join("staging.tmp"), b"partial").unwrap();
    let mut reopened = tmp.open();
    assert_eq!(reopened.save(), before);
    reopened.advance_to(799).unwrap();
    let expected = reopened.save();
    drop(reopened);
    assert_eq!(tmp.open().save(), expected);
}

#[test]
fn new_writer_detaches_existing_hard_links() {
    let tmp = Scratch::new();
    drop(tmp.create(23));
    let path = tmp.dir().join(TAPE);
    let second = tmp.0.join("other");
    fs::hard_link(&path, &second).unwrap();
    let before = fs::read(&second).unwrap();
    tmp.open().advance_to(24).unwrap();
    assert_eq!(before, fs::read(second).unwrap());
    assert_ne!(before, fs::read(path).unwrap());
    assert_eq!(tmp.open().boundary(), 24);
}

#[cfg(unix)]
#[test]
fn reject_links_for_base_tail_lock_and_staging() {
    use std::os::unix::fs::symlink;
    let tmp = Scratch::new();
    drop(tmp.create(256));
    for name in [BASE, TAPE, "writer.lock"] {
        let path = tmp.dir().join(name);
        let target = tmp.0.join(name);
        fs::rename(&path, &target).unwrap();
        symlink(&target, &path).unwrap();
        assert!(Log::open(&tmp.dir()).is_err());
        fs::remove_file(&path).unwrap();
        fs::rename(&target, &path).unwrap();
    }
    let target = tmp.0.join("keep");
    fs::write(&target, b"preserve").unwrap();
    symlink(&target, tmp.dir().join("staging.tmp")).unwrap();
    let mut disk = tmp.open();
    assert!(disk.advance_to(257).is_err());
    assert_eq!(fs::read(target).unwrap(), b"preserve");
}

#[test]
fn ambiguous_publication_blocks_retry_until_reopen() {
    let tmp = Scratch::new();
    drop(tmp.create(255));
    for stage in ["partial", "rows", "verified", "selected", "flushed"] {
        let mut disk = tmp.open();
        let before = disk.save();
        let turn = altered(&disk);
        let mut expected = Log::restore(&before).unwrap();
        if matches!(stage, "selected" | "flushed") {
            expected.commit(turn).unwrap();
        }
        faults::install("turn", stage, None);
        assert_eq!(
            disk.commit(turn).unwrap_err().kind(),
            ErrorKind::StorageFull
        );
        assert_eq!(disk.save(), before);
        assert!(disk.commit(turn).is_err());
        assert!(disk.advance_to(300).is_err());
        assert!(disk.append(&before).is_err());
        assert!(disk.export(&tmp.0.join("bad")).is_err());
        assert!(Host::bind(disk, 0, 2, true).is_err());
        assert_eq!(tmp.open().save(), expected.save());
    }
}

#[test]
fn interrupted_expedition_transitions_keep_the_rewards_and_clocks() {
    let tmp = Scratch::new();
    drop(tmp.create(0));
    let mut reference = seed();
    for tick in [377, 465, 900, 964, 3151, 3251, 3517] {
        let mut disk = tmp.open();
        disk.advance_to(tick).unwrap();
        reference.advance_to(tick).unwrap();
        assert_eq!(disk.save(), reference.save());
        let turn = Turn {
            commands: reference.game().scripted(),
            players: 15,
        };
        faults::install("turn", "verified", None);
        assert!(disk.commit(turn).is_err());
        drop(disk);
        let mut disk = tmp.open();
        assert_eq!(disk.save(), reference.save());
        faults::install("turn", "selected", None);
        assert!(disk.commit(turn).is_err());
        drop(disk);
        reference.commit(turn).unwrap();
        assert_eq!(tmp.open().save(), reference.save());
    }
    let end = tmp.open();
    assert!(end.done() && end.game().state().camp.delivered);
    assert_eq!(end.game().hunt().state().members.map(|p| p.rewards), [1; 4]);
}

#[test]
fn paused_host() {
    let Some(path) = env::var_os("TV_FORD_TEST_WORLD") else {
        return;
    };
    let root = Path::new(&path);
    let file = env::var("TV_FORD_TEST_FILE").unwrap();
    let stage = env::var("TV_FORD_TEST_STAGE").unwrap();
    let mut host = Host::bind(Log::open(root).unwrap(), 0, 2, true).unwrap();
    fs::write(root.join("port"), host.port().unwrap().to_string()).unwrap();
    host.wait(Duration::from_secs(15)).unwrap();
    faults::install(&file, &stage, Some(root.join("paused")));
    host.advance(None).unwrap();
    faults::point("host", "sent").unwrap();
    panic!("test host did not pause");
}

struct Child(std::process::Child);
impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Child {
    fn until<T>(&mut self, mut probe: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(result) = probe() {
                return result;
            }
            assert!(self.0.try_wait().unwrap().is_none(), "test host quit early");
            assert!(start.elapsed() < Duration::from_secs(20), "host timeout");
            thread::sleep(Duration::from_millis(4));
        }
    }
}
#[test]
fn process_loss_brackets_the_commit_and_guest_reply() {
    let cases = [
        (TAPE, "partial", false, false),
        (TAPE, "replaced", false, false),
        ("turn", "partial", false, false),
        ("turn", "rows", false, false),
        ("turn", "verified", false, false),
        ("turn", "selected", true, false),
        ("turn", "flushed", true, false),
        ("host", "sent", true, true),
    ];
    for (anchored, &(file, stage, published, sent)) in cases.iter().map(|c| (false, c)).chain(
        cases
            .iter()
            .filter(|(_, stage, _, _)| matches!(*stage, "verified" | "selected" | "sent"))
            .map(|c| (true, c)),
    ) {
        let tmp = Scratch::new();
        let root = tmp.dir();
        let before = if anchored {
            let mut log = placed(-1, (1_u64 << 53) - 256).persist(&root).unwrap();
            log.advance_to(255).unwrap();
            log.recording().unwrap()
        } else {
            tmp.create(255).recording().unwrap()
        };
        let mut child = Child(
            Command::new(env::current_exe().unwrap())
                .args(["--exact", "frontier::crew::store::tests::paused_host"])
                .env("TV_FORD_TEST_WORLD", &root)
                .env("TV_FORD_TEST_FILE", file)
                .env("TV_FORD_TEST_STAGE", stage)
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let port = child.until(|| {
            fs::read_to_string(root.join("port"))
                .ok()?
                .parse::<u16>()
                .ok()
        });
        let mut stream = TcpStream::connect(address(port)).unwrap();
        configure(&stream).unwrap();
        stream
            .write_all(&before.restore().unwrap().hello(1, false).unwrap())
            .unwrap();
        let acceptance = take::<ACCEPT>(&mut stream).unwrap();
        assert_eq!(acceptance[0], READY);
        let binding = u32::from_le_bytes(acceptance[1..5].try_into().unwrap());
        // Send a non-scripted input and wait for the instrumented child to stop.
        let msg = submission(binding, before.local().tick, manual()).unwrap();
        stream.write_all(&msg).unwrap();
        child.until(|| root.join("paused").exists().then_some(()));
        assert!(Log::open(&root).is_err());
        stream.set_nonblocking(true).unwrap();
        let mut packet = [0; 8];
        let mut expected = before.restore().unwrap();
        let turn = altered(&expected);
        if published {
            expected.commit(turn).unwrap();
        }
        if sent {
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream.read_exact(&mut packet).unwrap();
            assert_eq!(packet[..4], 255u32.to_le_bytes());
            assert_eq!(packet[4..], turn.encode().unwrap());
        } else {
            assert_eq!(
                stream.read(&mut packet).unwrap_err().kind(),
                ErrorKind::WouldBlock
            );
        }
        drop(child);
        drop(stream);
        let mut host = Host::bind(tmp.open(), 0, 2, true).unwrap();
        assert_eq!(
            host.log().recording().unwrap(),
            expected.recording().unwrap()
        );
        let port = host.port().unwrap();
        let other = thread::spawn(move || {
            let mut g = Guest::connect(before.restore().unwrap(), port, 1).unwrap();
            assert_eq!(g.traffic().catchup, u64::from(published));
            g.advance(None).unwrap();
            g.log().recording().unwrap()
        });
        host.wait(Duration::from_secs(6)).unwrap();
        host.advance(None).unwrap();
        let confirmed = other.join().unwrap();
        assert_eq!(confirmed, host.log().recording().unwrap());
        drop(host);
        assert_eq!(tmp.open().recording().unwrap(), confirmed);
    }
}

fn placed(x: i64, first: u64) -> Log {
    use crate::space3::{Position, WorldAnchor, WorldTick};
    let placement = Placement {
        anchor: WorldAnchor::new(Position::new([x, -1, -4_096_000_000]).unwrap()),
        first_tick: WorldTick(first),
    };
    Log::from_timeline(Timeline::at(Journal::new(sample()).unwrap(), Some(placement)).unwrap())
        .unwrap()
}

#[test]
fn placed_prefix_and_selected_tail_must_belong_to_the_same_world() {
    let tmp = Scratch::new();
    let first = (1_u64 << 53) - 1;
    let mut original = placed(-1, first);
    original.advance_to(7).unwrap();
    let start = original.recording().unwrap();
    let mut log = original.persist(&tmp.dir()).unwrap();
    let bytes = fs::read(tmp.dir().join(BASE)).unwrap();
    assert_eq!(bytes, serde_json::to_vec(&start).unwrap());
    assert!(Save::read(&bytes).is_err());
    let mut tail = start.restore().unwrap();
    let order = altered(&tail);
    tail.commit(order).unwrap();
    let longer = tail.recording().unwrap();
    for mut other in [seed(), placed(0, first), placed(-1, first + 1)] {
        other.advance_to(7).unwrap();
        other.commit(order).unwrap();
        assert!(log.append_recording(&other.recording().unwrap()).is_err());
        assert!(other.append_recording(&longer).is_err());
    }
    assert!(log.append(longer.local()).is_err());
    assert_eq!(log.recording().unwrap(), start);
    log.append_recording(&longer).unwrap();
    log.append_recording(&longer).unwrap();
    assert!(log.append_recording(&start).is_err());
    drop(log);
    let disk = tmp.open();
    assert_eq!(disk.recording().unwrap(), longer);
    let export = tmp.0.join("world.json");
    disk.export(&export).unwrap();
    assert_eq!(
        fs::read(export).unwrap(),
        serde_json::to_vec(&longer).unwrap()
    );
    drop(disk);

    let mut other = placed(0, first);
    other.advance_to(7).unwrap();
    fs::write(
        tmp.dir().join(BASE),
        serde_json::to_vec(&other.recording().unwrap()).unwrap(),
    )
    .unwrap();
    assert!(Log::open(&tmp.dir()).is_err());
    fs::write(tmp.dir().join(BASE), bytes).unwrap();
    assert_eq!(tmp.open().recording().unwrap(), longer);
}

#[test]
fn a_rejected_world_tick_never_advances_the_selected_prefix() {
    let tmp = Scratch::new();
    let mut log = placed(7, u64::MAX - 1).persist(&tmp.dir()).unwrap();
    let start = log.recording().unwrap();
    assert!(log.advance_to(2).is_err());
    assert_eq!(log.recording().unwrap(), start);
    assert!(start.scripted_end().is_err());
    let mut host = Host::bind(log, 0, 2, true).unwrap();
    host.advance(None).unwrap();
    let end = host.log().recording().unwrap();
    assert_eq!(host.log().world().unwrap().world_tick().0, u64::MAX);
    assert!(host.advance(None).is_err());
    assert!(host.poll().is_err());
    assert_eq!(
        Guest::connect(end.restore().unwrap(), host.port().unwrap(), 1)
            .err()
            .unwrap()
            .to_string(),
        "world_tick_overflow"
    );
    assert_eq!(host.log().recording().unwrap(), end);
    drop(host);
    let mut disk = tmp.open();
    assert_eq!(disk.recording().unwrap(), end);
    disk.export(&tmp.0.join("last.json")).unwrap();
    assert!(disk.advance_to(2).is_err());
    assert!(disk.commit(altered(&disk)).is_err());
    assert_eq!(disk.boundary(), 1);
    assert!(Host::bind(disk, 0, 2, true).is_err());
}

#[test]
fn uncertain_writes_keep_the_anchor_and_recover_the_selected_clock() {
    for stage in ["partial", "rows", "verified", "selected", "flushed"] {
        let tmp = Scratch::new();
        let mut seed = placed(-4_096_000_000, (1_u64 << 32) - 900);
        seed.advance_to(900).unwrap();
        let mut disk = seed.persist(&tmp.dir()).unwrap();
        let before = disk.recording().unwrap();
        let mut expected = before.restore().unwrap();
        let turn = Turn {
            commands: disk.game().scripted(),
            players: 15,
        };
        if matches!(stage, "selected" | "flushed") {
            expected.commit(turn).unwrap();
        }
        faults::install("turn", stage, None);
        assert_eq!(
            disk.commit(turn).unwrap_err().kind(),
            ErrorKind::StorageFull
        );
        assert!(disk.recording().is_err());
        assert_eq!(disk.world().unwrap().world_tick().0, 1_u64 << 32);
        assert_eq!(disk.placement(), expected.placement());
        assert_eq!(&disk.save(), before.local());
        assert!(disk.append_recording(&before).is_err());
        drop(disk);
        let recovered = tmp.open();
        assert_eq!(
            recovered.recording().unwrap(),
            expected.recording().unwrap()
        );
        assert_eq!(recovered.stamp(), expected.stamp());
    }
}
