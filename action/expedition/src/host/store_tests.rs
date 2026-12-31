use super::*;
use crate::frontier::{Button, MAX_TICKS, Mission, SAMPLE, Save};
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Instant,
};
use taktvale_host::publication::faults;
use taktvale_space::{Position, WorldAnchor, WorldTick};

const NEVER: fn() -> bool = || false;

fn seed() -> Log {
    Timeline::begin(Mission::read(SAMPLE.as_bytes()).unwrap(), None).unwrap()
}

fn placed(x: i64, first: u64) -> Log {
    let placement = Placement {
        anchor: WorldAnchor::new(Position::new([x, -1, -4_096_000_000]).unwrap()),
        first_tick: WorldTick(first),
    };
    Timeline::begin(Mission::read(SAMPLE.as_bytes()).unwrap(), Some(placement)).unwrap()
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
        let mut log = seed().create(&self.dir()).unwrap();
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

fn altered(log: &Log) -> [Input; 4] {
    let mut commands = log.game().scripted();
    commands[1] = manual();
    commands
}

#[test]
fn a_stored_expedition_takes_only_more_of_its_own_history() {
    let tmp = Scratch::new();
    let mut disk = tmp.create(221);
    let mut longer = disk.recording().unwrap().restore().unwrap();
    longer.append(&[altered(&longer)]).unwrap();
    longer.advance_to(1019).unwrap();
    disk.follow(&longer).unwrap();
    disk.follow(&longer).unwrap();
    disk.advance_to(1019).unwrap();
    let save = longer.recording().unwrap();

    assert!(disk.advance_to(1018).is_err());
    assert!(disk.advance_to(MAX_TICKS + 1).is_err());
    assert!(disk.follow(&seed()).is_err());
    let mut other = seed();
    other.advance_to(1020).unwrap();
    assert!(disk.follow(&other).is_err());
    assert_eq!(disk.recording().unwrap(), save);

    let out = tmp.0.join("portable.json");
    assert!(disk.export_recording(&tmp.dir().join("x.json")).is_err());
    disk.export_recording(&out).unwrap();
    assert!(disk.export_recording(&out).is_err());
    assert_eq!(Recording::read(&fs::read(&out).unwrap()).unwrap(), save);
    let mut stored = Some(disk);
    assert!(Guest::join(1, 0, false, &mut stored, NEVER).is_err());
    drop(stored);
    let reopened = tmp.open();
    assert_eq!(reopened.recording().unwrap(), save);
    assert_eq!(reopened.history().nth(221).unwrap()[1], manual());
}

#[test]
fn an_unreachable_boundary_changes_nothing() {
    let tmp = Scratch::new();
    let mut log = tmp.create(901);
    let before = log.position();
    assert!(log.advance_to(3519).is_err());
    assert_eq!(log.position(), before);
    log.advance_to(3518).unwrap();
    assert!(log.done());
    drop(log);
    let end = tmp.open();
    assert!(end.done() && end.game().state().camp.delivered);
    assert!(Host::listen(end, 0, 2, true).is_err());
}

#[test]
fn an_interrupted_turn_keeps_the_rewards_and_clocks() {
    let tmp = Scratch::new();
    drop(tmp.create(0));
    let mut reference = seed();
    for tick in [377, 465, 900, 964, 3151, 3251, 3517] {
        let mut disk = tmp.open();
        disk.advance_to(tick).unwrap();
        reference.advance_to(tick).unwrap();
        let turn = reference.game().scripted();
        for (stage, stored) in [("blocks", false), ("head", true)] {
            faults::install("append", stage, None);
            assert!(disk.append(&[turn]).is_err());
            assert!(disk.recording().is_err() && disk.append(&[turn]).is_err());
            drop(disk);
            if stored {
                reference.append(&[turn]).unwrap();
            }
            disk = tmp.open();
            assert_eq!(disk.recording().unwrap(), reference.recording().unwrap());
        }
    }
    let end = tmp.open();
    assert!(end.done() && end.game().state().camp.delivered);
    assert_eq!(end.game().hunt().state().members.map(|p| p.rewards), [1; 4]);
}

#[test]
fn a_place_in_the_world_is_part_of_the_history() {
    let tmp = Scratch::new();
    let first = (1_u64 << 53) - 1;
    let mut disk = placed(-1, first).create(&tmp.dir()).unwrap();
    disk.advance_to(7).unwrap();
    let start = disk.recording().unwrap();
    let mut longer = start.restore().unwrap();
    let turn = altered(&longer);
    longer.append(&[turn]).unwrap();
    for mut other in [seed(), placed(0, first), placed(-1, first + 1)] {
        other.advance_to(7).unwrap();
        other.append(&[turn]).unwrap();
        assert!(disk.follow(&other).is_err());
        assert!(other.follow(&longer).is_err());
    }
    assert_eq!(disk.recording().unwrap(), start);
    disk.follow(&longer).unwrap();
    drop(disk);
    let disk = tmp.open();
    assert_eq!(disk.recording().unwrap(), longer.recording().unwrap());
    let export = tmp.0.join("world.json");
    disk.export_recording(&export).unwrap();
    let bytes = fs::read(export).unwrap();
    assert!(Save::read(&bytes).is_err());
    let copy = Recording::read(&bytes).unwrap().restore().unwrap();
    assert_eq!(copy.world().placement(), disk.world().placement());
}

#[test]
fn the_last_world_tick_ends_every_way_to_continue() {
    let tmp = Scratch::new();
    let mut log = placed(7, u64::MAX - 1).create(&tmp.dir()).unwrap();
    let start = log.position();
    assert!(log.advance_to(2).is_err());
    assert_eq!(log.position(), start);
    let mut host = Host::listen(log, 0, 2, true).unwrap();
    host.turn(None, NEVER).unwrap();
    let world = host.log().world().placed().unwrap();
    assert_eq!(world.world_tick().0, u64::MAX);
    assert!(host.log().done());
    assert!(host.turn(None, NEVER).is_err());
    drop(host);
    let mut disk = tmp.open();
    assert_eq!(disk.boundary(), 1);
    assert!(disk.advance_to(2).is_err());
    assert!(disk.append(&[altered(&disk)]).is_err());
    assert!(Host::listen(disk, 0, 2, true).is_err());
}

#[test]
fn paused_host() {
    let Some(path) = env::var_os("TV_FORD_TEST_WORLD") else {
        return;
    };
    let root = PathBuf::from(path);
    let stage = env::var("TV_FORD_TEST_STAGE").unwrap();
    let mut host = Host::listen(Log::open(&root).unwrap(), 0, 2, true).unwrap();
    fs::write(root.join("port"), host.port().unwrap().to_string()).unwrap();
    let start = Instant::now();
    assert!(
        host.gather(|| start.elapsed() > Duration::from_secs(15))
            .unwrap()
    );
    let name = if stage == "sent" { "host" } else { "append" };
    faults::install(name, &stage, Some(root.join("paused")));
    host.turn(None, NEVER).unwrap();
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
fn a_killed_host_never_showed_a_turn_that_it_lost() {
    for (stage, stored, sent) in [
        ("blocks", false, false),
        ("head", true, false),
        ("durable", true, false),
        ("cleared", true, false),
        ("sent", true, true),
    ] {
        let tmp = Scratch::new();
        let root = tmp.dir();
        let mut disk = placed(-1, (1_u64 << 53) - 256).create(&root).unwrap();
        disk.advance_to(255).unwrap();
        let before = disk.recording().unwrap();
        drop(disk);
        let mut child = Child(
            Command::new(env::current_exe().unwrap())
                .args(["--exact", "host::store_tests::paused_host"])
                .env("TV_FORD_TEST_WORLD", &root)
                .env("TV_FORD_TEST_STAGE", stage)
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let port = child.until(|| fs::read_to_string(root.join("port")).ok()?.parse().ok());
        let mut known = Some(before.restore().unwrap());
        let mut guest = Guest::join(port, 1, false, &mut known, NEVER).unwrap();
        child.until(|| {
            guest.play(|| Some(manual())).unwrap();
            root.join("paused").exists().then_some(())
        });
        thread::sleep(Duration::from_millis(20));
        guest.play(|| Some(manual())).unwrap();
        assert_eq!(guest.log().boundary(), 255 + u32::from(sent));
        assert!(Log::open(&root).is_err());
        drop(child);

        let mut expected = before.restore().unwrap();
        if stored {
            expected.append(&[altered(&expected)]).unwrap();
        }
        let mut known = guest.into_log();
        let mut host = Host::listen(tmp.open(), 0, 2, true).unwrap();
        assert_eq!(host.log().position(), expected.position());
        let port = host.port().unwrap();
        let back = thread::spawn(move || {
            let mut guest = Guest::join(port, 1, false, &mut known, NEVER).unwrap();
            assert_eq!(guest.traffic().catchup, u64::from(stored && !sent));
            guest.next(|| None, NEVER).unwrap();
            guest.into_log().unwrap().stamp()
        });
        host.gather(NEVER).unwrap();
        host.turn(None, NEVER).unwrap();
        assert_eq!(back.join().unwrap(), host.log().stamp());
        drop(host);
        assert_eq!(tmp.open().boundary(), 256 + u32::from(stored));
    }
}
