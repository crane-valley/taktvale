use super::{file::NAME, *};
use crate::publication::faults;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

/// A sum that `N` multiplies before every event. Another `N` is another set of rules.
#[derive(Clone)]
pub struct Sum<const N: u64 = 31>(u64);

impl<const N: u64> World for Sum<N> {
    const FORMAT: [u8; 8] = *b"SUMMED01";
    const RULES: Hash = [N as u8; 32];
    const CHECK: u64 = 4;
    type Event = [u8; 5];
    type Effect = u64;

    fn start(bytes: &[u8]) -> io::Result<Self> {
        let bytes = bytes.try_into().map_err(|_| invalid("Expected a sum"))?;
        Ok(Self(u64::from_le_bytes(bytes)))
    }
    fn write(event: Self::Event, out: &mut Writer<'_>) -> WriteResult<()> {
        out.put(&event)
    }
    fn read(bytes: &[u8]) -> io::Result<Self::Event> {
        bytes.try_into().map_err(|_| invalid("Expected five bytes"))
    }
    fn apply(&mut self, event: Self::Event) -> io::Result<u64> {
        if event == [13; 5] {
            return Err(invalid("Unlucky event"));
        }
        for byte in event {
            self.0 = self.0.wrapping_mul(N).wrapping_add(byte.into());
        }
        Ok(self.0)
    }
    fn digest(&self) -> Hash {
        Sha256::digest(self.0.to_le_bytes()).into()
    }
}

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "taktvale-journal-{}-{}-\u{5ddd}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(name);
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    pub fn world(&self) -> PathBuf {
        self.0.join("world")
    }
    fn file(&self) -> PathBuf {
        self.world().join(NAME)
    }
    fn create(&self, events: usize) -> Journal<Sum> {
        let mut world = sum().create(&self.world()).unwrap();
        world.append(&run(0..events)).unwrap();
        world
    }
    fn open(&self) -> io::Result<Journal<Sum>> {
        Journal::open(&self.world())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn sum<const N: u64>() -> Journal<Sum<N>> {
    Journal::new(1u64.to_le_bytes().into()).unwrap()
}

pub fn run(range: std::ops::Range<usize>) -> Vec<[u8; 5]> {
    range.map(|i| [1, 2, 3, i as u8, (i >> 8) as u8]).collect()
}

fn same<const N: u64>(a: &Journal<Sum<N>>, b: &Journal<Sum<N>>) -> bool {
    a.position() == b.position() && a.stamp() == b.stamp() && a.events == b.events
}

#[test]
fn a_world_opens_with_its_whole_history() {
    let disk = Scratch::new();
    let mut memory = sum();
    drop(disk.create(0));
    for to in [1, 2, 900, 1349, 1350, 1351, 4000, 4097, 12_000] {
        let mut world = disk.open().unwrap();
        let from = memory.position().at as usize;
        for event in run(from..to.min(from + 40)) {
            world.append(&[event]).unwrap();
            memory.append(&[event]).unwrap();
        }
        let rest = run(memory.position().at as usize..to);
        assert_eq!(world.append(&rest).unwrap(), memory.append(&rest).unwrap());
        assert!(same(&world, &memory));
        assert!(disk.open().is_err());
        drop(world);
        assert!(same(&Journal::inspect(&disk.world()).unwrap(), &memory));
    }
    assert!(disk.open().unwrap().history().eq(run(0..12_000)));
    assert_eq!(fs::read_dir(disk.world()).unwrap().count(), 2);
}

#[test]
fn an_interrupted_append_keeps_a_confirmed_world() {
    for confirmed in [5, 1340] {
        for (stage, stored) in [
            ("blocks", false),
            ("partial", false),
            ("head", true),
            ("durable", true),
            ("cleared", true),
        ] {
            let disk = Scratch::new();
            let mut world = disk.create(confirmed);
            let batch = run(confirmed..confirmed + 30);
            faults::install("append", stage, None);
            let error = world.append(&batch).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::StorageFull);
            assert!(world.append(&batch).is_err() && world.copy().is_err());
            let mut expected = sum();
            expected
                .append(&run(0..confirmed + if stored { 30 } else { 0 }))
                .unwrap();
            let mut world = disk.open().unwrap();
            assert!(same(&world, &expected), "{confirmed} {stage}");
            let next = world.position().at as usize;
            world.append(&run(next..next + 9)).unwrap();
            expected.append(&run(next..next + 9)).unwrap();
            drop(world);
            assert!(same(&disk.open().unwrap(), &expected));
        }
    }
}

#[test]
fn a_new_head_without_its_blocks_leaves_the_old_one() {
    let disk = Scratch::new();
    let mut world = disk.create(1340);
    let before = fs::read(disk.file()).unwrap().len();
    faults::install("append", "head", None);
    assert!(world.append(&run(1340..1370)).is_err());
    let mut bytes = fs::read(disk.file()).unwrap();
    bytes[before..].fill(0);
    fs::write(disk.file(), bytes).unwrap();
    assert_eq!(disk.open().unwrap().position().at, 1340);
}

#[test]
fn damage_to_a_confirmed_batch_never_brings_back_an_older_world() {
    let disk = Scratch::new();
    let mut world = disk.create(2000);
    world.append(&run(2000..2001)).unwrap();
    drop(world);
    let good = fs::read(disk.file()).unwrap();
    let old = 12_288..20_480;
    let named = |at: &usize| good[*at] != 0 && !old.contains(at);
    for at in (0..good.len())
        .step_by(97)
        .filter(named)
        .chain([0, 9, 17, 25])
    {
        let mut bytes = good.clone();
        bytes[at] ^= 1;
        assert!(Journal::<Sum>::unpack(&bytes).is_err(), "{at}");
    }
    for length in [0, 7, 4096, 20480, good.len() - 1] {
        assert!(Journal::<Sum>::unpack(&good[..length]).is_err(), "{length}");
    }
    fs::remove_file(disk.file()).unwrap();
    assert!(disk.open().is_err());
}

#[test]
fn appends_leave_confirmed_blocks_and_linked_copies_alone() {
    let disk = Scratch::new();
    let mut world = disk.create(3000);
    let before = fs::read(disk.file()).unwrap();
    for i in 3000..5000 {
        world.append(&run(i..i + 1)).unwrap();
    }
    let after = fs::read(disk.file()).unwrap();
    assert!(before.len() < after.len());
    assert_eq!(before[20480..], after[20480..before.len()]);
    drop(world);

    let link = disk.0.join("copy");
    fs::hard_link(disk.file(), &link).unwrap();
    disk.open().unwrap().append(&run(5000..5001)).unwrap();
    assert_eq!(after, fs::read(&link).unwrap());
    assert_ne!(after, fs::read(disk.file()).unwrap());
}

#[test]
fn a_copy_keeps_its_place_in_the_history() {
    let disk = Scratch::new();
    let world = disk.create(700);
    let file = disk.0.join("copy");
    assert!(world.export(&disk.world().join("copy")).is_err());
    world.export(&file).unwrap();
    assert!(world.export(&file).is_err());
    let copy = Journal::<Sum>::import(&file).unwrap();
    assert!(!copy.stored() && same(&copy, &world));
    let copy = copy.create(&disk.0.join("other")).unwrap();
    assert_eq!(copy.pack(), world.pack());
}

#[test]
fn only_the_same_state_opens_under_other_rules() {
    let mut world = sum::<31>();
    assert!(Journal::<Sum<33>>::unpack(&world.pack()).is_ok());
    world.append(&run(0..3)).unwrap();
    assert!(Journal::<Sum<33>>::unpack(&world.pack()).is_err());
}

#[test]
fn a_position_proves_the_history_before_it() {
    let mut world = sum::<31>();
    let mut known = vec![];
    for i in 0..9000 {
        if i % 1000 == 0 || i % STRIDE as usize == 0 {
            known.push((world.position(), world.events.len()));
        }
        world.append(&run(i..i + 1)).unwrap();
    }
    for (from, offset) in known {
        assert_eq!(world.since(from), Some(offset));
        let (count, bytes) = world.part(offset, u64::MAX, usize::MAX);
        assert_eq!(count, 9000 - from.at);
        let mut other = sum::<31>();
        other
            .replay(world.part(0, from.at, usize::MAX).1, |_, _, _| {})
            .unwrap();
        assert!(other.leads_to(&world));
        other.replay(bytes, |_, _, _| {}).unwrap();
        assert!(same(&other, &world));

        let mut wrong = from;
        wrong.tip[0] ^= 1;
        assert_eq!(world.since(wrong), None);
        wrong = from;
        wrong.at += 1;
        assert_eq!(world.since(wrong), None);
    }
    let end = world.position();
    assert_eq!(world.since(end), Some(world.events.len()));
    assert_eq!(world.since(Position { at: 9001, ..end }), None);
    assert_eq!(
        world.since(Position {
            at: u64::MAX,
            ..end
        }),
        None
    );
}

#[test]
fn a_part_ends_between_two_events() {
    let mut world = sum::<31>();
    world.append(&run(0..10)).unwrap();
    assert_eq!(world.part(0, 9, 23).0, 3);
    assert_eq!(world.part(6, 2, 23), (2, &world.events[6..18]));
    assert_eq!(world.part(60, 9, 23), (0, &[][..]));
}

#[test]
fn a_wrong_event_breaks_the_journal() {
    for log in [
        &[0][..],
        &[5, 1, 2, 3, 4],
        &[4, 1, 2, 3, 4],
        &[65; 66],
        &[5, 1, 1, 1, 1, 1, 5, 13, 13, 13, 13, 13],
    ] {
        let mut world = sum::<31>();
        assert!(world.replay(log, |_, _, _| {}).is_err());
        assert!(world.append(&run(0..1)).is_err());
        assert!(sum::<31>().follow(&world).is_err());
    }
    assert!(Journal::<Sum>::new(vec![0; 7]).is_err());
    assert!(Journal::<Sum>::new(vec![0; MAX_START + 1]).is_err());
}
